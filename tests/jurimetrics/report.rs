use super::{closed_case, day, grant, open_case, seed, user};
use app::models::{Firm, LegalCase, User};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn jurimetrics_page_needs_jurimetria_ver(app: Application) -> laravel::Result<()> {
    seed().await?;
    app.get("/erp/juridico/jurimetria").await.assert_redirect();
    let admin = user("admin").await?;
    app.get("/erp/juridico/jurimetria?de=2026-01&ate=2026-12")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Jurimetria/Index");
    let clerk = user("colaborador").await?;
    app.get("/erp/juridico/jurimetria")
        .acting_as(&clerk)
        .await
        .assert_forbidden();
    // The report tab needs the report permission AND the jurimetrics one.
    grant("colaborador", "relatorios.ver").await?;
    app.get("/erp/relatorios?aba=exito")
        .acting_as(&clerk)
        .await
        .assert_forbidden();
    grant("colaborador", "jurimetria.ver").await?;
    app.get("/erp/relatorios?aba=exito").acting_as(&clerk).await.assert_ok();
    Ok(())
}

/// Five closed cases make a group the admin sees. With one of them sealed, a lawyer who cannot see it counts four and
/// sees nothing at all: no total, no group, no hint that a fifth case exists.
#[laravel::test]
async fn sealed_cases_the_viewer_cannot_see_change_no_count(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let lawyer = user("autonomo").await?;
    grant("autonomo", "relatorios.ver").await?;
    for _ in 0..4 {
        closed_case(firm_id, admin.id, "procedente", false).await?;
    }
    closed_case(firm_id, admin.id, "improcedente", true).await?;
    let range = "de=2026-01&ate=2026-12";

    assert_exito_tab_hides_sealed(&app, admin.clone(), lawyer.clone(), range).await;

    assert_jurimetria_overview_hides_sealed(&app, admin.clone(), lawyer.clone(), range).await;
    Ok(())
}

#[laravel::test]
async fn other_firms_outcomes_never_count(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let other_firm = create!(Firm::factory() {}).await?.id;
    for _ in 0..6 {
        closed_case(other_firm, admin.id, "procedente", false).await?;
    }
    for _ in 0..5 {
        closed_case(firm_id, admin.id, "acordo", false).await?;
    }
    app.get("/erp/juridico/jurimetria?de=2026-01&ate=2026-12")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("overview.total.n", 5)
        .equals("overview.total.settlements", 5);
    Ok(())
}

#[laravel::test]
async fn small_groups_are_suppressed_in_the_report_and_its_csv(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    for _ in 0..5 {
        closed_case(firm_id, admin.id, "procedente", false).await?;
    }
    // Four cases of another area: counted in the total, but their group is not shown.
    for _ in 0..4 {
        create!(LegalCase::factory() {
            firm_id: firm_id,
            responsible_user_id: Some(admin.id),
            status: "closed",
            practice_area: Some("direito-tributario".to_owned()),
            outcome: Some("improcedente".to_owned()),
            outcome_at: Some(day("2026-03-01")),
        })
        .await?;
    }
    let query = "de=2026-01&ate=2026-12";
    app.get(format!("/erp/relatorios?aba=exito&{query}"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("report.metrics.0.value", 9)
        .has_count("report.rows", 1);
    let body = app
        .get(format!("/erp/relatorios/exito/csv?{query}"))
        .acting_as(&admin)
        .await
        .assert_download("relatorio-exito.csv")
        .text();
    assert!(body.contains("Direito do Trabalho"), "{body}");
    assert!(!body.contains("Tributário"), "small group left out of the CSV: {body}");
    Ok(())
}

// --- Estimate ----------------------------------------------------------------------------------------------------

#[laravel::test]
async fn estimate_needs_ten_similar_cases_and_hides_unseen_cases(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let lawyer = user("autonomo").await?;
    let target = open_case(firm_id, admin.id, false).await?;
    let sealed_open = open_case(firm_id, admin.id, true).await?;
    let path = format!("/erp/juridico/jurimetria?de=2026-01&ate=2026-12&processo={target}");

    assert_estimate_withheld_below_ten(&app, firm_id, admin.clone(), &path).await?;

    assert_estimate_appears_at_ten(&app, firm_id, admin.clone(), &path).await?;

    assert_unseen_cases_are_not_found(&app, lawyer, sealed_open).await;
    // Closed cases are not estimated.
    let closed = closed_case(firm_id, admin.id, "acordo", false).await?;
    app.get(format!("/erp/juridico/jurimetria?processo={closed}"))
        .acting_as(&admin)
        .await
        .assert_redirect();
    Ok(())
}

#[laravel::test]
async fn estimate_for_another_firms_case_is_not_found(app: Application) -> laravel::Result<()> {
    seed().await?;
    let admin = user("admin").await?;
    let other_firm = create!(Firm::factory() {}).await?.id;
    let foreign = open_case(other_firm, admin.id, false).await?;
    app.get(format!("/erp/juridico/jurimetria?processo={foreign}"))
        .acting_as(&admin)
        .await
        .assert_not_found();
    Ok(())
}

// --- LGPD export -------------------------------------------------------------------------------------------------

#[laravel::test]
async fn lgpd_export_includes_the_outcome_of_non_sealed_cases(_: Application) -> laravel::Result<()> {
    use app::models::Contact;
    use app::services::lgpd_requests::export::{build_contact_export_package, render_readable_summary};

    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let contact = create!(Contact::factory() { firm_id: firm_id, contact_type: "client" }).await?;
    let case_id = closed_case(firm_id, admin.id, "acordo", false).await?;
    query!("UPDATE legal_cases SET contact_id = {contact.id}, outcome_amount_cents = 250000 WHERE id = {case_id}")
        .update()
        .await?;
    let sealed_id = closed_case(firm_id, admin.id, "procedente", true).await?;
    query!("UPDATE legal_cases SET contact_id = {contact.id} WHERE id = {sealed_id}")
        .update()
        .await?;

    let package = build_contact_export_package(firm_id, contact.id).await?;
    assert_eq!(package.legal_cases.len(), 1, "sealed case stays out");
    let exported = &package.legal_cases[0];
    assert_eq!(exported.outcome.as_deref(), Some("acordo"));
    assert_eq!(exported.outcome_amount_cents, Some(250_000));
    assert!(render_readable_summary(&package).contains("desfecho: acordo"));
    Ok(())
}

async fn assert_exito_tab_hides_sealed(app: &Application, admin: User, lawyer: User, range: &str) {
    app.get(format!("/erp/relatorios?aba=exito&{range}"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("report.metrics.0.value", 5)
        .equals("report.metrics.1.value", 8000)
        .has_count("report.rows", 1);

    app.get(format!("/erp/relatorios?aba=exito&{range}"))
        .acting_as(&lawyer)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("report.rows", 0)
        .equals("report.metrics.0.value", json!(null))
        .equals("report.metrics.1.value", json!(null));
}

async fn assert_jurimetria_overview_hides_sealed(app: &Application, admin: User, lawyer: User, range: &str) {
    app.get(format!("/erp/juridico/jurimetria?{range}"))
        .acting_as(&lawyer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("overview.total", json!(null))
        .has_count("overview.distribution", 0)
        .has_count("overview.dimensions.0.groups", 0);
    app.get(format!("/erp/juridico/jurimetria?{range}"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("overview.total.n", 5)
        .has_count("overview.dimensions.0.groups", 1)
        .equals("overview.dimensions.0.groups.0.n", 5);
}

async fn assert_estimate_withheld_below_ten(
    app: &Application,
    firm_id: i64,
    admin: User,
    path: &str,
) -> laravel::Result<()> {
    for _ in 0..9 {
        closed_case(firm_id, admin.id, "procedente", false).await?;
    }
    app.get(path)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("estimate.estimate", json!(null));
    Ok(())
}

async fn assert_estimate_appears_at_ten(
    app: &Application,
    firm_id: i64,
    admin: User,
    path: &str,
) -> laravel::Result<()> {
    closed_case(firm_id, admin.id, "improcedente", false).await?;
    app.get(path)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("estimate.estimate.sample", 10)
        .equals("estimate.estimate.success_bp", 9000)
        .equals("estimate.estimate.basis", "area_court");
    Ok(())
}

async fn assert_unseen_cases_are_not_found(app: &Application, lawyer: User, sealed_open: i64) {
    // A sealed open case the lawyer cannot see is a 404, like a missing one.
    app.get(format!("/erp/juridico/jurimetria?processo={sealed_open}"))
        .acting_as(&lawyer)
        .await
        .assert_not_found();
    app.get("/erp/juridico/jurimetria?processo=9999999")
        .acting_as(&lawyer)
        .await
        .assert_not_found();
}

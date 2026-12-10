//! Case outcomes and jurimetrics (#71, #186, ADR 0071): the outcome form (permission, visibility, stale revision,
//! locking, activity without values), the jurimetrics page and the Taxa de êxito report tab (permissions, sealed and
//! other-firm exclusion, small-cell suppression, estimate threshold), and the LGPD export of the outcome.

use app::models::{ActivityLog, Firm, LegalCase, User};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;
use serde_json::json;

const AREA: &str = "direito-do-trabalho";
const COURT: &str = "TRT-2";

fn day(text: &str) -> civil::Date {
    text.parse().expect("valid civil date")
}

async fn seed(app: &Application) -> laravel::Result<i64> {
    app.seed(app::seeders::database).await;
    Ok(Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?
        .id)
}

async fn user(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

async fn grant(login: &str, permission: &str) -> laravel::Result<()> {
    let email = format!("{login}@gammarogoncalves.com.br");
    query!(
        "INSERT INTO profile_permission (profile_id, permission_id)
         SELECT fu.profile_id, p.id FROM firm_user fu
         JOIN users u ON u.id = fu.user_id, permissions p
         WHERE u.email = {email} AND p.key = {permission}
         ON CONFLICT DO NOTHING"
    )
    .insert()
    .await?;
    Ok(())
}

/// A closed case with a recorded outcome in `AREA` at `COURT`.
async fn closed_case(firm_id: i64, responsible: i64, outcome: &str, sealed: bool) -> laravel::Result<i64> {
    Ok(create!(LegalCase::factory() {
        firm_id: firm_id,
        responsible_user_id: Some(responsible),
        is_sealed: sealed,
        status: "closed",
        practice_area: Some(AREA.to_owned()),
        court: Some(COURT.to_owned()),
        opened_on: Some(day("2026-01-01")),
        outcome: Some(outcome.to_owned()),
        outcome_at: Some(day("2026-03-01")),
    })
    .await?
    .id)
}

async fn open_case(firm_id: i64, responsible: i64, sealed: bool) -> laravel::Result<i64> {
    Ok(create!(LegalCase::factory() {
        firm_id: firm_id,
        responsible_user_id: Some(responsible),
        is_sealed: sealed,
        status: "active",
        practice_area: Some(AREA.to_owned()),
        court: Some(COURT.to_owned()),
        opened_on: Some(day("2026-01-01")),
    })
    .await?
    .id)
}

fn outcome_path(case_id: i64) -> String {
    format!("/erp/juridico/cases/{case_id}/desfecho")
}

#[derive(laravel::db::FromRow)]
struct OutcomeRow {
    outcome: Option<String>,
    outcome_at: Option<civil::Date>,
    outcome_amount_cents: Option<i64>,
    revision: i64,
}

async fn stored(case_id: i64) -> laravel::Result<OutcomeRow> {
    Ok(
        query!("SELECT outcome, outcome_at, outcome_amount_cents, revision FROM legal_cases WHERE id = {case_id}")
            .select_as::<OutcomeRow>()
            .await?
            .into_iter()
            .next()
            .expect("case row"),
    )
}

// --- Outcome form ------------------------------------------------------------------------------------------------

#[laravel::test]
async fn outcome_edit_needs_case_edit_permission(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let admin = user("admin").await?;
    let case_id = open_case(firm_id, admin.id, false).await?;
    let clerk = user("colaborador").await?;
    app.put(outcome_path(case_id))
        .acting_as(&clerk)
        .form([
            ("revision", "1"),
            ("outcome", "procedente"),
            ("outcome_at", "2026-02-01"),
        ])
        .await
        .assert_forbidden();
    assert!(stored(case_id).await?.outcome.is_none());
    Ok(())
}

#[laravel::test]
async fn outcome_is_saved_with_revision_and_activity_without_values(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let admin = user("admin").await?;
    let case_id = open_case(firm_id, admin.id, false).await?;

    app.put(outcome_path(case_id))
        .acting_as(&admin)
        .form([
            ("revision", "1"),
            ("outcome", "acordo"),
            ("outcome_at", "2026-02-01"),
            ("outcome_amount", "1.500,50"),
        ])
        .await
        .assert_redirect();
    let row = stored(case_id).await?;
    assert_eq!(row.outcome.as_deref(), Some("acordo"));
    assert_eq!(row.outcome_at, Some(day("2026-02-01")));
    assert_eq!(row.outcome_amount_cents, Some(150_050));
    assert_eq!(row.revision, 2);

    let log = ActivityLog::query()
        .filter(ActivityLog::subject_id.eq(case_id) & ActivityLog::action.eq("legal_case.outcome_updated"))
        .first_or_fail()
        .await?;
    let metadata = log.metadata.to_string();
    assert!(metadata.contains("outcome"), "field names are logged: {metadata}");
    assert!(
        !metadata.contains("acordo") && !metadata.contains("150"),
        "no values: {metadata}"
    );

    // Saving the same values again changes nothing: no revision bump, no second log row.
    app.put(outcome_path(case_id))
        .acting_as(&admin)
        .form([
            ("revision", "2"),
            ("outcome", "acordo"),
            ("outcome_at", "2026-02-01"),
            ("outcome_amount", "1.500,50"),
        ])
        .await
        .assert_redirect();
    assert_eq!(stored(case_id).await?.revision, 2);

    // Blank outcome clears it, with its date and amount.
    app.put(outcome_path(case_id))
        .acting_as(&admin)
        .form([
            ("revision", "2"),
            ("outcome", ""),
            ("outcome_at", "2026-02-01"),
            ("outcome_amount", "10,00"),
        ])
        .await
        .assert_redirect();
    let cleared = stored(case_id).await?;
    assert!(cleared.outcome.is_none() && cleared.outcome_at.is_none() && cleared.outcome_amount_cents.is_none());
    assert_eq!(cleared.revision, 3);
    Ok(())
}

#[laravel::test]
async fn a_stale_tab_is_refused_with_409(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let admin = user("admin").await?;
    let case_id = open_case(firm_id, admin.id, false).await?;
    app.put(outcome_path(case_id))
        .acting_as(&admin)
        .form([
            ("revision", "1"),
            ("outcome", "procedente"),
            ("outcome_at", "2026-02-01"),
        ])
        .await
        .assert_redirect();
    app.put(outcome_path(case_id))
        .acting_as(&admin)
        .form([
            ("revision", "1"),
            ("outcome", "improcedente"),
            ("outcome_at", "2026-02-02"),
        ])
        .await
        .assert_status(409);
    let row = stored(case_id).await?;
    assert_eq!(row.outcome.as_deref(), Some("procedente"));
    assert_eq!(row.revision, 2);
    Ok(())
}

#[laravel::test]
async fn outcome_input_is_validated(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let admin = user("admin").await?;
    let case_id = open_case(firm_id, admin.id, false).await?;
    app.put(outcome_path(case_id))
        .acting_as(&admin)
        .form([("revision", "1"), ("outcome", "procedente"), ("outcome_at", "")])
        .await
        .assert_invalid_messages(&[("outcome_at", "Informe a data do desfecho.")]);
    app.put(outcome_path(case_id))
        .acting_as(&admin)
        .form([("revision", "1"), ("outcome", "vitoria"), ("outcome_at", "2026-02-01")])
        .await
        .assert_invalid(&["outcome"]);
    app.put(outcome_path(case_id))
        .acting_as(&admin)
        .form([
            ("revision", "1"),
            ("outcome", "procedente"),
            ("outcome_at", "2999-01-01"),
        ])
        .await
        .assert_invalid(&["outcome_at"]);
    app.put(outcome_path(case_id))
        .acting_as(&admin)
        .form([
            ("revision", "1"),
            ("outcome", "acordo"),
            ("outcome_at", "2026-02-01"),
            ("outcome_amount", "abc"),
        ])
        .await
        .assert_invalid(&["outcome_amount"]);
    assert!(stored(case_id).await?.outcome.is_none());
    Ok(())
}

/// A sealed case the editor cannot see and another firm's case are the same 404 as a missing one.
#[laravel::test]
async fn outcome_edit_hides_sealed_and_foreign_cases(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
    let admin = user("admin").await?;
    let lawyer = user("autonomo").await?;
    let sealed = open_case(firm_id, admin.id, true).await?;
    let other_firm = create!(Firm::factory() {}).await?.id;
    let foreign = open_case(other_firm, admin.id, false).await?;
    let form = [
        ("revision", "1"),
        ("outcome", "procedente"),
        ("outcome_at", "2026-02-01"),
    ];
    app.put(outcome_path(sealed))
        .acting_as(&lawyer)
        .form(form)
        .await
        .assert_not_found();
    app.put(outcome_path(foreign))
        .acting_as(&admin)
        .form(form)
        .await
        .assert_not_found();
    app.put(outcome_path(9_999_999))
        .acting_as(&admin)
        .form(form)
        .await
        .assert_not_found();
    assert!(stored(sealed).await?.outcome.is_none());
    assert!(stored(foreign).await?.outcome.is_none());
    Ok(())
}

// --- Jurimetrics page and report tab -------------------------------------------------------------------------------

#[laravel::test]
async fn jurimetrics_page_needs_jurimetria_ver(app: Application) -> laravel::Result<()> {
    seed(&app).await?;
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
    let firm_id = seed(&app).await?;
    let admin = user("admin").await?;
    let lawyer = user("autonomo").await?;
    grant("autonomo", "relatorios.ver").await?;
    for _ in 0..4 {
        closed_case(firm_id, admin.id, "procedente", false).await?;
    }
    closed_case(firm_id, admin.id, "improcedente", true).await?;
    let range = "de=2026-01&ate=2026-12";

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
    Ok(())
}

#[laravel::test]
async fn other_firms_outcomes_never_count(app: Application) -> laravel::Result<()> {
    let firm_id = seed(&app).await?;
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
    let firm_id = seed(&app).await?;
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
    let firm_id = seed(&app).await?;
    let admin = user("admin").await?;
    let lawyer = user("autonomo").await?;
    let target = open_case(firm_id, admin.id, false).await?;
    let sealed_open = open_case(firm_id, admin.id, true).await?;
    let path = format!("/erp/juridico/jurimetria?de=2026-01&ate=2026-12&processo={target}");

    for _ in 0..9 {
        closed_case(firm_id, admin.id, "procedente", false).await?;
    }
    app.get(&path)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("estimate.estimate", json!(null));

    closed_case(firm_id, admin.id, "improcedente", false).await?;
    app.get(&path)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("estimate.estimate.sample", 10)
        .equals("estimate.estimate.success_bp", 9000)
        .equals("estimate.estimate.basis", "area_court");

    // A sealed open case the lawyer cannot see is a 404, like a missing one.
    app.get(format!("/erp/juridico/jurimetria?processo={sealed_open}"))
        .acting_as(&lawyer)
        .await
        .assert_not_found();
    app.get("/erp/juridico/jurimetria?processo=9999999")
        .acting_as(&lawyer)
        .await
        .assert_not_found();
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
    seed(&app).await?;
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
async fn lgpd_export_includes_the_outcome_of_non_sealed_cases(app: Application) -> laravel::Result<()> {
    use app::models::Contact;
    use app::services::lgpd_requests::export::{build_contact_export_package, render_readable_summary};

    let firm_id = seed(&app).await?;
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

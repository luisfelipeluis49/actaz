use super::{AREA, COURT, day, seed, user};
use app::models::{Contact, LegalCase};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn closed_polo_case(
    firm_id: i64,
    responsible: i64,
    outcome: &str,
    polo: Option<&str>,
    sealed: bool,
) -> laravel::Result<i64> {
    Ok(create!(LegalCase::factory() {
        firm_id: firm_id,
        responsible_user_id: Some(responsible),
        is_sealed: sealed,
        status: "closed",
        practice_area: Some(AREA.to_owned()),
        court: Some(COURT.to_owned()),
        client_polo: polo.map(str::to_owned),
        opened_on: Some(day("2026-01-01")),
        outcome: Some(outcome.to_owned()),
        outcome_at: Some(day("2026-03-01")),
    })
    .await?
    .id)
}

#[laravel::test]
async fn jurimetrics_splits_and_filters_by_polo_and_hides_sealed(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let lawyer = user("autonomo").await?;

    for _ in 0..4 {
        closed_polo_case(firm_id, admin.id, "procedente", Some("ativo"), false).await?;
    }
    closed_polo_case(firm_id, admin.id, "improcedente", Some("ativo"), true).await?;
    for _ in 0..5 {
        closed_polo_case(firm_id, admin.id, "improcedente", Some("passivo"), false).await?;
    }

    let range = "de=2026-01&ate=2026-12";
    assert_polo_dimension_visibility(&app, &admin, &lawyer, range).await;
    assert_polo_filter_and_validation(&app, &admin, &lawyer, range).await;
    Ok(())
}

async fn assert_polo_dimension_visibility(
    app: &Application,
    admin: &app::models::User,
    lawyer: &app::models::User,
    range: &str,
) {
    app.get(format!("/erp/juridico/jurimetria?{range}"))
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("client_polos", json!(["ativo", "passivo", "terceiro"]))
        .equals("filters.polo", json!(null))
        .equals("overview.dimensions.3.key", "polo")
        .has_count("overview.dimensions.3.groups", 2);

    app.get(format!("/erp/juridico/jurimetria?{range}"))
        .acting_as(lawyer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("overview.total.n", 9)
        .has_count("overview.dimensions.3.groups", 1)
        .equals("overview.dimensions.3.groups.0.key", "passivo");
}

async fn assert_polo_filter_and_validation(
    app: &Application,
    admin: &app::models::User,
    lawyer: &app::models::User,
    range: &str,
) {
    app.get(format!("/erp/juridico/jurimetria?{range}&polo=ativo"))
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("filters.polo", "ativo")
        .equals("overview.total.n", 5)
        .equals("overview.total.success_bp", 8000);

    app.get(format!("/erp/juridico/jurimetria?{range}&polo=ativo"))
        .acting_as(lawyer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("overview.total", json!(null));

    app.get(format!("/erp/juridico/jurimetria?{range}&polo=invalido"))
        .acting_as(admin)
        .await
        .assert_invalid(&["polo"]);
}

#[laravel::test]
async fn jurimetrics_estimate_uses_area_court_polo_basis(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let target = create!(LegalCase::factory() {
        firm_id: firm_id,
        responsible_user_id: Some(admin.id),
        status: "active",
        practice_area: Some(AREA.to_owned()),
        court: Some(COURT.to_owned()),
        client_polo: Some("ativo".to_owned()),
        opened_on: Some(day("2026-01-01")),
    })
    .await?;

    for _ in 0..8 {
        closed_polo_case(firm_id, admin.id, "procedente", Some("ativo"), false).await?;
    }
    for _ in 0..2 {
        closed_polo_case(firm_id, admin.id, "improcedente", Some("ativo"), false).await?;
    }
    for _ in 0..10 {
        closed_polo_case(firm_id, admin.id, "improcedente", Some("passivo"), false).await?;
    }

    app.get(format!(
        "/erp/juridico/jurimetria?de=2026-01&ate=2026-12&processo={}",
        target.id
    ))
    .acting_as(&admin)
    .await
    .assert_ok()
    .assert_inertia()
    .equals("estimate.estimate.basis", "area_court_polo")
    .equals("estimate.estimate.sample", 10)
    .equals("estimate.estimate.success_bp", 8000);

    Ok(())
}

#[laravel::test]
async fn lgpd_export_includes_client_polo_for_non_sealed_cases(_: Application) -> laravel::Result<()> {
    use app::services::lgpd_requests::export::{build_contact_export_package, render_readable_summary};

    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let contact = create!(Contact::factory() { firm_id: firm_id, contact_type: "client" }).await?;
    let public_id = closed_polo_case(firm_id, admin.id, "procedente", Some("ativo"), false).await?;
    query!("UPDATE legal_cases SET contact_id = {contact.id} WHERE id = {public_id}")
        .update()
        .await?;
    let sealed_id = closed_polo_case(firm_id, admin.id, "procedente", Some("passivo"), true).await?;
    query!("UPDATE legal_cases SET contact_id = {contact.id} WHERE id = {sealed_id}")
        .update()
        .await?;

    let package = build_contact_export_package(firm_id, contact.id).await?;
    assert_eq!(package.legal_cases.len(), 1);
    assert_eq!(package.legal_cases[0].client_polo.as_deref(), Some("ativo"));
    let summary = render_readable_summary(&package);
    assert!(summary.contains("polo: polo ativo"), "{summary}");
    assert!(!summary.contains("polo passivo"), "{summary}");
    Ok(())
}

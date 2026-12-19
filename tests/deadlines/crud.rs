use super::support::{World, deadline_form, world};
use app::models::Deadline;
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn storing_a_deadline_runs_the_engine_and_keeps_the_trail(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .form(deadline_form(w.case_a.id, w.admin_a.id))
        .await
        .assert_redirect();
    assert_stored_deadline_row(&app, &w).await;

    let deadline = Deadline::query()
        .filter(Deadline::legal_case_id.eq(w.case_a.id))
        .first()
        .await?
        .expect("stored deadline");
    assert_calculation_trail(&deadline);

    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": w.firm_a.id,
            "user_id": w.admin_a.id,
            "action": "deadline.created",
            "subject_id": deadline.id,
        }),
    )
    .await;

    Ok(())
}

fn assert_calculation_trail(deadline: &Deadline) {
    let calculation = deadline.calculation.as_ref().expect("calculation stored");
    assert_eq!(calculation["rule_version"], app::support::deadlines::RULE_VERSION);
    assert!(calculation["trail"].as_array().is_some_and(|t| !t.is_empty()));
    // TJSP 2026 is a seeded, complete court calendar year (#25), so the "not configured" warning is gone and no
    // TJSP day falls between 08/09 and 29/09/2026 (Provimento CSM nº 2.813/2025).
    assert!(
        !calculation["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["code"] == "court_calendar_missing")
    );
}

// Availability Fri 04/09/2026, Mon 07/09 holiday → publication Tue 08/09 → 15 business days → Tue 29/09/2026
// (Art. 219, Art. 224 §§2º-3º CPC). Soft target: 2 business days before → Fri 25/09/2026.
async fn assert_stored_deadline_row(app: &Application, w: &World) {
    app.assert_database_has(
        "deadlines",
        json!({
            "firm_id": w.firm_a.id,
            "legal_case_id": w.case_a.id,
            "title": "Contestação",
            "kind": "procedural",
            "trigger_kind": "availability",
            "availability_date": "2026-09-04",
            "publication_date": "2026-09-08",
            "fatal_deadline": "2026-09-29",
            "soft_deadline": "2026-09-25",
            "court_ref": "8.26",
            "unit": "business_days",
            "length": 15,
            "soft_offset_days": 2,
        }),
    )
    .await;
}

#[laravel::test]
async fn index_lists_only_open_deadlines_of_the_firm(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    create!(Deadline::factory() {
        firm_id: w.firm_a.id,
        legal_case_id: w.case_a.id,
        title: "Prazo Aberto A",
    })
    .await?;

    app.get("/erp/juridico/prazos")
        .acting_as(&w.collaborator_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Deadlines/Index")
        .has_count("deadlines", 1)
        .first("deadlines", |d| d.equals("title", "Prazo Aberto A").etc())
        .equals("can_manage", false);

    // Filtering by another firm's case never reveals its deadlines.
    app.get(format!("/erp/juridico/prazos?legal_case_id={}", w.case_b.id))
        .acting_as(&w.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("deadlines", 0)
        .equals("can_manage", true);

    app.get("/erp/juridico/prazos")
        .acting_as(&w.admin_b)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("deadlines", 1)
        .first("deadlines", |d| d.equals("title", "Prazo Secreto B").etc());

    Ok(())
}

#[laravel::test]
async fn guests_and_users_without_permission_are_rejected(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    app.get("/erp/juridico/prazos").await.assert_redirect();

    // Collaborator has law.cases.view but not law.cases.manage.
    app.get("/erp/juridico/prazos/novo")
        .acting_as(&w.collaborator_a)
        .await
        .assert_forbidden();
    app.post("/erp/juridico/prazos")
        .acting_as(&w.collaborator_a)
        .form(deadline_form(w.case_a.id, w.admin_a.id))
        .await
        .assert_forbidden();
    app.get(format!(
        "/erp/juridico/prazos/calculo?legal_case_id={}&kind=procedural&trigger_kind=publication&trigger_date=2026-03-06&length=5&unit=business_days",
        w.case_a.id
    ))
    .acting_as(&w.collaborator_a)
    .await
    .assert_forbidden();

    let deadline_a = create!(Deadline::factory() {
        firm_id: w.firm_a.id,
        legal_case_id: w.case_a.id,
    })
    .await?;
    app.post(format!("/erp/juridico/prazos/{}/conclusao", deadline_a.id))
        .acting_as(&w.collaborator_a)
        .await
        .assert_forbidden();
    assert!(Deadline::find_or_fail(deadline_a.id).await?.completed_at.is_none());

    Ok(())
}

#[laravel::test]
async fn another_firms_cases_and_deadlines_are_not_found(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .form(deadline_form(w.case_b.id, w.admin_a.id))
        .await
        .assert_not_found();

    app.get(format!(
        "/erp/juridico/prazos/calculo?legal_case_id={}&kind=procedural&trigger_kind=publication&trigger_date=2026-03-06&length=5&unit=business_days",
        w.case_b.id
    ))
    .acting_as(&w.admin_a)
    .await
    .assert_not_found();

    app.post(format!("/erp/juridico/prazos/{}/conclusao", w.deadline_b.id))
        .acting_as(&w.admin_a)
        .await
        .assert_not_found();

    let deadline_b = Deadline::find_or_fail(w.deadline_b.id).await?;
    assert!(deadline_b.completed_at.is_none());
    app.assert_database_count("deadlines", 1).await;

    Ok(())
}

#[laravel::test]
async fn assignee_must_belong_to_the_firm(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .from("/erp/juridico/prazos/novo")
        .form(deadline_form(w.case_a.id, w.admin_b.id))
        .await
        .assert_redirect_back_with_errors(&["assignee_id"]);

    app.assert_database_missing("deadlines", json!({ "legal_case_id": w.case_a.id }))
        .await;

    Ok(())
}

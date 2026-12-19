use super::support::{World, deadline_form, world};
use app::models::{Deadline, LegalCase};
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn invalid_rule_combinations_return_field_errors(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    // Art. 219 CPC: procedural deadlines are counted in business days.
    let mut form = deadline_form(w.case_a.id, w.admin_a.id);
    form.retain(|(k, _)| *k != "unit");
    form.push(("unit", "days".to_string()));
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .from("/erp/juridico/prazos/novo")
        .form(form)
        .await
        .assert_redirect_back_with_errors(&["unit"]);

    let mut form = deadline_form(w.case_a.id, w.admin_a.id);
    form.retain(|(k, _)| *k != "title");
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .from("/erp/juridico/prazos/novo")
        .form(form)
        .await
        .assert_redirect_back_with_errors(&["title"]);

    let mut form = deadline_form(w.case_a.id, w.admin_a.id);
    form.push(("court_ref", "TJSP".to_string()));
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .from("/erp/juridico/prazos/novo")
        .form(form)
        .await
        .assert_redirect_back_with_errors(&["court_ref"]);

    app.assert_database_missing("deadlines", json!({ "legal_case_id": w.case_a.id }))
        .await;

    Ok(())
}

#[laravel::test]
async fn preview_returns_the_calculation_without_storing(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    // Publication Fri 06/03/2026 → Mon 9 … Fri 13/03 (5 business days, Art. 224 §3º CPC).
    app.get(format!(
        "/erp/juridico/prazos/calculo?legal_case_id={}&kind=procedural&trigger_kind=publication&trigger_date=2026-03-06&length=5&unit=business_days&soft_offset_days=2",
        w.case_a.id
    ))
    .acting_as(&w.admin_a)
    .await
    .assert_ok()
    .assert_json_path("ready", true)
    .assert_json_path("court_ref", "8.26")
    .assert_json_path("calculation.fatal_date", "2026-03-13")
    .assert_json_path("calculation.soft_date", "2026-03-11");

    app.get(format!("/erp/juridico/prazos/calculo?legal_case_id={}", w.case_a.id))
        .acting_as(&w.admin_a)
        .await
        .assert_ok()
        .assert_json_path("ready", false);

    app.assert_database_missing("deadlines", json!({ "legal_case_id": w.case_a.id }))
        .await;

    Ok(())
}

#[laravel::test]
async fn completing_a_deadline_needs_a_filed_proof_and_logs_it(app: Application) -> laravel::Result<()> {
    // #29: one-click completion is gone. `/conclusao` is the double-check of a filed deadline (see
    // tests/deadline_workflow.rs for the full workflow); an open deadline without a filing stays open.
    let w = world().await?;
    let deadline = create!(Deadline::factory() {
        firm_id: w.firm_a.id,
        legal_case_id: w.case_a.id,
    })
    .await?;

    app.post(format!("/erp/juridico/prazos/{}/conclusao", deadline.id))
        .acting_as(&w.admin_a)
        .from("/erp/juridico/prazos")
        .form([("proof_matches", "1")])
        .await
        .assert_invalid(&["workflow"]);
    assert!(Deadline::find_or_fail(deadline.id).await?.completed_at.is_none());
    app.assert_database_missing("activity_log", json!({ "action": "deadline.completed" }))
        .await;

    app.get("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .has_count("deadlines", 1)
        .equals("deadlines.0.workflow_status", "triage");

    Ok(())
}

#[laravel::test]
async fn create_form_offers_only_the_firms_cases_that_are_not_closed(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    // #23 statuses: active, suspended, closed, archived.
    create!(LegalCase::factory() {
        firm_id: w.firm_a.id,
        title: "Processo Encerrado",
        status: "closed",
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: w.firm_a.id,
        title: "Processo Arquivado",
        status: "archived",
    })
    .await?;

    app.get("/erp/juridico/prazos/novo")
        .acting_as(&w.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Deadlines/Create")
        .has_count("cases", 1)
        .first("cases", |c| {
            c.equals("title", "Ação de Cobrança A")
                .equals("court_ref", "8.26")
                .etc()
        });

    Ok(())
}

#[laravel::test]
async fn the_page_json_payload_is_accepted(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    // Exactly what Create.tsx sends through useForm + transform (Inertia posts JSON).
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .json(json!({
            "legal_case_id": w.case_a.id,
            "title": "Réplica",
            "kind": "substantive",
            "trigger_kind": "manual",
            "trigger_date": "2027-01-31",
            "length": 1,
            "unit": "months",
            "doubled_reason": null,
            "assignee_id": null,
            "court_ref": null,
            "soft_offset_days": 2,
        }))
        .await
        .assert_redirect();

    // Código Civil, Art. 132 §3º: 31/01/2027 + 1 month → no 31/02 → 01/03/2027.
    app.assert_database_has(
        "deadlines",
        json!({
            "legal_case_id": w.case_a.id,
            "title": "Réplica",
            "kind": "substantive",
            "fatal_deadline": "2027-03-01",
        }),
    )
    .await;

    Ok(())
}

fn substantive_form(case_id: i64, nature: Option<&str>) -> Vec<(&'static str, String)> {
    let mut form = vec![
        ("legal_case_id", case_id.to_string()),
        ("title", "Notificação extrajudicial".to_string()),
        ("kind", "substantive".to_string()),
        ("trigger_kind", "manual".to_string()),
        ("trigger_date", "2026-07-12".to_string()),
        ("length", "30".to_string()),
        ("unit", "days".to_string()),
        ("court_ref", "4.03".to_string()),
        ("soft_offset_days", "2".to_string()),
    ];
    if let Some(nature) = nature {
        form.push(("substantive_nature", nature.to_string()));
    }
    form
}

#[laravel::test]
async fn substantive_deadlines_store_their_nature_and_default_to_judicial(app: Application) -> laravel::Result<()> {
    // #98 item 2. 12/07/2026 + 30 days → Tue 11/08/2026, an Art. 62 IV day at the TRF3 (court only).
    // Extrajudicial: not extended (CC Art. 132 §1º) → 11/08. Judicial (and unset): extended → Wed 12/08/2026.
    let w = world().await?;

    assert_extrajudicial_and_default_judicial_rows(&app, &w).await;
    assert_procedural_drops_the_nature(&app, &w).await?;
    assert_legacy_null_nature_recalculates_as_judicial(&w).await?;

    // The preview takes the nature too.
    app.get(format!(
        "/erp/juridico/prazos/calculo?legal_case_id={}&kind=substantive&trigger_kind=manual&trigger_date=2026-07-12&length=30&unit=days&court_ref=4.03&substantive_nature=extrajudicial",
        w.case_a.id
    ))
    .acting_as(&w.admin_a)
    .await
    .assert_ok()
    .assert_json_path("calculation.fatal_date", "2026-08-11");

    Ok(())
}

async fn assert_extrajudicial_and_default_judicial_rows(app: &Application, w: &World) {
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .form(substantive_form(w.case_a.id, Some("extrajudicial")))
        .await
        .assert_redirect();
    app.assert_database_has(
        "deadlines",
        json!({
            "legal_case_id": w.case_a.id,
            "kind": "substantive",
            "substantive_nature": "extrajudicial",
            "fatal_deadline": "2026-08-11",
        }),
    )
    .await;

    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .form(substantive_form(w.case_a.id, None))
        .await
        .assert_redirect();
    app.assert_database_has(
        "deadlines",
        json!({
            "legal_case_id": w.case_a.id,
            "kind": "substantive",
            "substantive_nature": "judicial",
            "fatal_deadline": "2026-08-12",
        }),
    )
    .await;
}

async fn assert_procedural_drops_the_nature(app: &Application, w: &World) -> laravel::Result<()> {
    // A procedural deadline never stores a nature, even if one is sent.
    let mut procedural = deadline_form(w.case_a.id, w.admin_a.id);
    procedural.push(("substantive_nature", "extrajudicial".to_string()));
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .form(procedural)
        .await
        .assert_redirect();
    let stored = Deadline::query()
        .filter(Deadline::legal_case_id.eq(w.case_a.id) & Deadline::kind.eq("procedural"))
        .first()
        .await?
        .expect("procedural deadline");
    assert!(stored.substantive_nature.is_none());
    Ok(())
}

async fn assert_legacy_null_nature_recalculates_as_judicial(w: &World) -> laravel::Result<()> {
    // A substantive deadline stored before #98 (NULL nature) is recalculated as judicial.
    let legacy = create!(Deadline::factory() {
        firm_id: w.firm_a.id,
        legal_case_id: w.case_a.id,
        kind: "substantive",
        trigger_kind: Some(app::support::deadlines::TriggerKind::Manual),
        trigger_date: Some("2026-07-12".parse::<laravel::time::civil::Date>().unwrap()),
        length: Some(30),
        unit: Some(app::support::deadlines::LengthUnit::Days),
        court_ref: Some("4.03".to_string()),
    })
    .await?;
    let request = app::models::deadline::request_for(&legacy).expect("engine inputs");
    assert_eq!(request.substantive_nature, None);
    let calculation = app::models::deadline::calculate_or_invalid(w.firm_a.id, &request).await?;
    assert_eq!(calculation.fatal_date.to_string(), "2026-08-12");

    Ok(())
}

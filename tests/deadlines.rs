use app::models::{Deadline, Firm, FirmUser, LegalCase, Profile, User};
use app::seeders;
use laravel::model::create;
use laravel::testing::prelude::*;

struct World {
    firm_a: Firm,
    admin_a: User,
    collaborator_a: User,
    case_a: LegalCase,
    admin_b: User,
    case_b: LegalCase,
    deadline_b: Deadline,
}

async fn world(app: &Application) -> laravel::Result<World> {
    app.seed(seeders::database).await;

    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded admin");
    let collaborator_a = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded collaborator");

    let case_a = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Ação de Cobrança A",
        case_number: Some("0001234-56.2026.8.26.0100".to_string()),
    })
    .await?;

    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    let admin_b = create!(User::factory() {
        name: "Admin B",
        email: "admin-b@outro.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;
    let case_b = create!(LegalCase::factory() {
        firm_id: firm_b.id,
        title: "Processo Sigiloso B",
    })
    .await?;
    let deadline_b = create!(Deadline::factory() {
        firm_id: firm_b.id,
        legal_case_id: case_b.id,
        title: "Prazo Secreto B",
    })
    .await?;

    Ok(World {
        firm_a,
        admin_a,
        collaborator_a,
        case_a,
        admin_b,
        case_b,
        deadline_b,
    })
}

fn deadline_form(case_id: i64, assignee_id: i64) -> Vec<(&'static str, String)> {
    vec![
        ("legal_case_id", case_id.to_string()),
        ("title", "Contestação".to_string()),
        ("kind", "procedural".to_string()),
        ("trigger_kind", "availability".to_string()),
        ("trigger_date", "2026-09-04".to_string()),
        ("length", "15".to_string()),
        ("unit", "business_days".to_string()),
        ("assignee_id", assignee_id.to_string()),
        ("soft_offset_days", "2".to_string()),
    ]
}

#[laravel::test]
async fn storing_a_deadline_runs_the_engine_and_keeps_the_trail(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;

    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin_a)
        .form(deadline_form(w.case_a.id, w.admin_a.id))
        .await
        .assert_redirect();

    // Availability Fri 04/09/2026, Mon 07/09 holiday → publication Tue 08/09 → 15 business days → Tue 29/09/2026
    // (Art. 219, Art. 224 §§2º-3º CPC). Soft target: 2 business days before → Fri 25/09/2026.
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

    let deadline = Deadline::query()
        .filter(Deadline::legal_case_id.eq(w.case_a.id))
        .first()
        .await?
        .expect("stored deadline");
    let calculation = deadline.calculation.expect("calculation stored");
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

#[laravel::test]
async fn index_lists_only_open_deadlines_of_the_firm(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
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
    let w = world(&app).await?;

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
    let w = world(&app).await?;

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
    let w = world(&app).await?;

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

#[laravel::test]
async fn invalid_rule_combinations_return_field_errors(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;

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
    let w = world(&app).await?;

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
    let w = world(&app).await?;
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
    let w = world(&app).await?;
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
    let w = world(&app).await?;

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
    let w = world(&app).await?;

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

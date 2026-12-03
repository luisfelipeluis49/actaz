//! Hearings and expert examinations (#30): CRUD, validation, permissions, tenancy, agenda integration and
//! deadlines derived through the engine. Spec: `docs/domain/hearings.md`.

use app::models::{
    ActivityLog, Deadline, ExpertExamination, Firm, FirmUser, Hearing, LegalCase, Permission, Profile,
    ProfilePermission, User,
};
use app::seeders;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, civil};
use serde_json::Value;

struct Fixture {
    firm_a: Firm,
    admin_a: User,
    collaborator_a: User,
    admin_b: User,
    case_a: LegalCase,
    case_b: LegalCase,
}

async fn seed(app: &Application) -> laravel::Result<Fixture> {
    app.seed(seeders::database).await;

    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = seeded_user("admin@gammarogoncalves.com.br").await?;
    let collaborator_a = seeded_user("colaborador@gammarogoncalves.com.br").await?;

    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("seeded profile");
    let admin_b = create!(User::factory() {
        name: "Admin B",
        email: "admin-b@outro.com.br",
    })
    .await?;
    add_member(&firm_b, &admin_b, admin_profile.id).await?;

    let case_a = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Ação de indenização",
        case_number: Some("0001234-56.2026.8.26.0100".to_string()),
    })
    .await?;
    let case_b = create!(LegalCase::factory() {
        firm_id: firm_b.id,
        title: "Caso do outro escritório",
    })
    .await?;

    Ok(Fixture {
        firm_a,
        admin_a,
        collaborator_a,
        admin_b,
        case_a,
        case_b,
    })
}

async fn seeded_user(email: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .expect("seeded user"))
}

async fn add_member(firm: &Firm, user: &User, profile_id: i64) -> laravel::Result<()> {
    create!(FirmUser {
        firm_id: firm.id,
        user_id: user.id,
        profile_id,
        active: true,
    })
    .await?;
    Ok(())
}

/// A member of `firm` whose profile holds exactly `keys`.
async fn member_with_permissions(firm: &Firm, keys: &[&str]) -> laravel::Result<User> {
    let profile = Profile::factory().create().await?;
    for key in keys {
        let permission = Permission::query()
            .filter(Permission::key.eq(*key))
            .first()
            .await?
            .expect("seeded permission");
        create!(ProfilePermission {
            profile_id: profile.id,
            permission_id: permission.id,
        })
        .await?;
    }
    let user = User::factory().create().await?;
    add_member(firm, &user, profile.id).await?;
    Ok(user)
}

fn date(text: &str) -> civil::Date {
    text.parse().expect("valid date")
}

fn instant(text: &str) -> Timestamp {
    text.parse().expect("valid timestamp")
}

fn ids_of(items: &[Value], kind: &str) -> Vec<i64> {
    items
        .iter()
        .filter(|item| item["kind"] == kind)
        .map(|item| item["id"].as_i64().expect("id"))
        .collect()
}

fn hearing_form(case_id: i64) -> Vec<(&'static str, String)> {
    vec![
        ("legal_case_id", case_id.to_string()),
        ("hearing_type", "conciliation".to_string()),
        ("starts_at", "2026-12-10T23:30".to_string()),
        ("ends_at", "2026-12-11T00:30".to_string()),
        ("mode", "virtual".to_string()),
        ("link", "https://videoconferencia.example.jus.br/sala/42".to_string()),
        ("status", "scheduled".to_string()),
    ]
}

fn examination_form(case_id: i64) -> Vec<(&'static str, String)> {
    vec![
        ("legal_case_id", case_id.to_string()),
        ("expert_name", "Dra. Perita Exemplo".to_string()),
        ("specialty", "Engenharia civil".to_string()),
        ("appointment_order_date", "2026-12-01".to_string()),
        ("examination_at", "2026-12-15T14:00".to_string()),
        ("examination_place", "Rua Exemplo, 100 — São Paulo/SP".to_string()),
        ("report_due_on", "2027-02-10".to_string()),
        ("assistant_expert_name", "Assistente Exemplo".to_string()),
        ("fee", "R$ 1.234,56".to_string()),
        ("status", "scheduled".to_string()),
    ]
}

async fn actions_for(subject_type: &str, subject_id: i64) -> laravel::Result<Vec<String>> {
    Ok(ActivityLog::query()
        .filter(ActivityLog::subject_type.eq(subject_type) & ActivityLog::subject_id.eq(subject_id))
        .order_by(ActivityLog::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|log| log.action)
        .collect())
}

// --- Hearings ----------------------------------------------------------------------------------------------------

#[laravel::test]
async fn hearings_are_created_in_utc_updated_and_deleted_with_activity(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;

    let mut form = hearing_form(fx.case_a.id);
    form.push(("responsible_user_id", fx.collaborator_a.id.to_string()));
    app.post("/erp/juridico/audiencias")
        .acting_as(&fx.admin_a)
        .form(form)
        .await
        .assert_redirect();

    let hearing = Hearing::query()
        .filter(Hearing::legal_case_id.eq(fx.case_a.id))
        .first()
        .await?
        .expect("hearing created");
    assert_eq!(hearing.firm_id, fx.firm_a.id);
    assert_eq!(
        hearing.starts_at,
        instant("2026-12-11T02:30:00Z"),
        "23:30 in São Paulo (UTC-3) is 02:30 UTC"
    );
    assert_eq!(hearing.ends_at, Some(instant("2026-12-11T03:30:00Z")));
    assert_eq!(hearing.status, "scheduled");
    assert_eq!(hearing.created_by_id, Some(fx.admin_a.id));

    let mut form = hearing_form(fx.case_a.id);
    form.retain(|(key, _)| *key != "status");
    form.push(("status", "held".to_string()));
    form.push(("outcome_notes", "Acordo não obtido; designada instrução.".to_string()));
    form.push(("responsible_user_id", fx.collaborator_a.id.to_string()));
    app.put(format!("/erp/juridico/audiencias/{}", hearing.id))
        .acting_as(&fx.admin_a)
        .form(form)
        .await
        .assert_redirect();

    let updated = Hearing::find_or_fail(hearing.id).await?;
    assert_eq!(updated.status, "held");
    app.assert_database_has(
        "activity_log",
        json!({
            "action": "hearing.status_changed",
            "subject_id": hearing.id,
            "metadata": { "legal_case_id": fx.case_a.id, "from": "scheduled", "to": "held" },
        }),
    )
    .await;
    let updated_log = ActivityLog::query()
        .filter(ActivityLog::action.eq("hearing.updated") & ActivityLog::subject_id.eq(hearing.id))
        .first()
        .await?
        .expect("update logged");
    assert_eq!(
        updated_log.metadata["fields"],
        json!(["status", "outcome_notes"]),
        "metadata keeps field names, never values"
    );

    app.delete(format!("/erp/juridico/audiencias/{}", hearing.id))
        .acting_as(&fx.admin_a)
        .await
        .assert_redirect();
    app.assert_database_missing("hearings", json!({ "id": hearing.id }))
        .await;
    assert_eq!(
        actions_for("Hearing", hearing.id).await?,
        vec![
            "hearing.created",
            "hearing.updated",
            "hearing.status_changed",
            "hearing.deleted"
        ]
    );

    Ok(())
}

#[laravel::test]
async fn hearing_validation_messages_are_in_portuguese(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;

    app.post("/erp/juridico/audiencias")
        .acting_as(&fx.admin_a)
        .form([("legal_case_id", fx.case_a.id.to_string())])
        .await
        .assert_invalid_messages(&[
            ("hearing_type", "Selecione o tipo de audiência"),
            ("starts_at", "Informe a data e a hora de início"),
            ("mode", "Selecione a modalidade"),
            ("status", "Selecione a situação"),
        ]);

    let mut form = hearing_form(fx.case_a.id);
    form.retain(|(key, _)| *key != "link");
    app.post("/erp/juridico/audiencias")
        .acting_as(&fx.admin_a)
        .form(form)
        .await
        .assert_invalid_messages(&[("link", "Informe o link da audiência virtual")]);

    let mut form = hearing_form(fx.case_a.id);
    form.retain(|(key, _)| *key != "mode");
    form.push(("mode", "in_person".to_string()));
    app.post("/erp/juridico/audiencias")
        .acting_as(&fx.admin_a)
        .form(form)
        .await
        .assert_invalid_messages(&[("location", "Informe o local da audiência presencial")]);

    let mut form = hearing_form(fx.case_a.id);
    form.retain(|(key, _)| *key != "ends_at" && *key != "link");
    form.push(("ends_at", "2026-12-10T22:00".to_string()));
    form.push(("link", "não é um link".to_string()));
    app.post("/erp/juridico/audiencias")
        .acting_as(&fx.admin_a)
        .form(form)
        .await
        .assert_invalid_messages(&[("link", "Informe um link válido")]);

    let mut form = hearing_form(fx.case_a.id);
    form.retain(|(key, _)| *key != "ends_at");
    form.push(("ends_at", "2026-12-10T22:00".to_string()));
    app.post("/erp/juridico/audiencias")
        .acting_as(&fx.admin_a)
        .form(form)
        .await
        .assert_invalid_messages(&[("ends_at", "O término deve ser depois do início")]);

    app.assert_database_count("hearings", 0).await;

    Ok(())
}

// --- Expert examinations -----------------------------------------------------------------------------------------

#[laravel::test]
async fn expert_examinations_store_fees_in_cents_and_log_status_changes(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;

    app.post("/erp/juridico/pericias")
        .acting_as(&fx.admin_a)
        .form(examination_form(fx.case_a.id))
        .await
        .assert_redirect();

    let examination = ExpertExamination::query()
        .filter(ExpertExamination::legal_case_id.eq(fx.case_a.id))
        .first()
        .await?
        .expect("examination created");
    assert_eq!(examination.firm_id, fx.firm_a.id);
    assert_eq!(examination.fee_cents, Some(123_456));
    assert_eq!(examination.currency, "BRL");
    assert_eq!(examination.appointment_order_date, Some(date("2026-12-01")));
    assert_eq!(examination.report_due_on, Some(date("2027-02-10")));
    assert_eq!(examination.examination_at, Some(instant("2026-12-15T17:00:00Z")));

    let mut form = examination_form(fx.case_a.id);
    form.retain(|(key, _)| *key != "status");
    form.push(("status", "report_filed".to_string()));
    app.put(format!("/erp/juridico/pericias/{}", examination.id))
        .acting_as(&fx.admin_a)
        .form(form)
        .await
        .assert_redirect();
    assert_eq!(
        ExpertExamination::find_or_fail(examination.id).await?.status,
        "report_filed"
    );

    app.delete(format!("/erp/juridico/pericias/{}", examination.id))
        .acting_as(&fx.admin_a)
        .await
        .assert_redirect();
    app.assert_database_missing("expert_examinations", json!({ "id": examination.id }))
        .await;
    assert_eq!(
        actions_for("ExpertExamination", examination.id).await?,
        vec![
            "expert_examination.created",
            "expert_examination.updated",
            "expert_examination.status_changed",
            "expert_examination.deleted"
        ]
    );

    Ok(())
}

#[laravel::test]
async fn expert_examination_validation_messages_are_in_portuguese(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;

    app.post("/erp/juridico/pericias")
        .acting_as(&fx.admin_a)
        .form([
            ("legal_case_id", fx.case_a.id.to_string()),
            ("fee", "1234.56".to_string()),
            ("status", "unknown".to_string()),
            ("examination_at", "15/12/2026".to_string()),
        ])
        .await
        .assert_invalid_messages(&[
            ("expert_name", "Informe o nome do perito"),
            ("fee", "Informe o valor em reais"),
            ("status", "Selecione uma situação válida"),
            ("examination_at", "Informe data e hora válidas"),
        ]);

    app.assert_database_count("expert_examinations", 0).await;

    Ok(())
}

#[laravel::test]
async fn the_dialog_json_payloads_with_blank_optionals_are_accepted(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;

    app.post("/erp/juridico/pericias")
        .acting_as(&fx.admin_a)
        .json(json!({
            "legal_case_id": fx.case_a.id.to_string(),
            "expert_name": "Perito sem datas",
            "specialty": "",
            "appointment_order_date": "",
            "examination_at": "",
            "examination_place": "",
            "report_due_on": "",
            "assistant_expert_name": "",
            "fee": "",
            "status": "appointed",
            "responsible_user_id": "",
            "notes": "",
        }))
        .await
        .assert_redirect();
    let examination = ExpertExamination::query()
        .filter(ExpertExamination::expert_name.eq("Perito sem datas"))
        .first()
        .await?
        .expect("examination created");
    assert_eq!(examination.fee_cents, None);
    assert_eq!(examination.examination_at, None);

    app.post("/erp/juridico/audiencias")
        .acting_as(&fx.admin_a)
        .json(json!({
            "legal_case_id": fx.case_a.id.to_string(),
            "hearing_type": "instruction",
            "starts_at": "2026-12-20T09:00",
            "ends_at": "",
            "mode": "in_person",
            "location": "Fórum João Mendes Jr., sala 1",
            "link": "",
            "status": "scheduled",
            "responsible_user_id": "",
            "outcome_notes": "",
        }))
        .await
        .assert_redirect();
    let hearing = Hearing::query()
        .filter(Hearing::hearing_type.eq("instruction"))
        .first()
        .await?
        .expect("hearing created");
    assert_eq!(hearing.ends_at, None);
    assert_eq!(hearing.link, None);

    Ok(())
}

// --- Permissions and tenancy -------------------------------------------------------------------------------------

#[laravel::test]
async fn members_without_case_management_can_read_but_not_write(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let hearing = create!(Hearing::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
    })
    .await?;
    let examination = create!(ExpertExamination::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
    })
    .await?;

    app.get("/erp/juridico/audiencias-pericias")
        .acting_as(&fx.collaborator_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Hearings/Index")
        .equals("permissions.can_manage", false);

    app.post("/erp/juridico/audiencias")
        .acting_as(&fx.collaborator_a)
        .form(hearing_form(fx.case_a.id))
        .await
        .assert_forbidden();
    app.put(format!("/erp/juridico/audiencias/{}", hearing.id))
        .acting_as(&fx.collaborator_a)
        .form(hearing_form(fx.case_a.id))
        .await
        .assert_forbidden();
    app.delete(format!("/erp/juridico/audiencias/{}", hearing.id))
        .acting_as(&fx.collaborator_a)
        .await
        .assert_forbidden();
    app.post("/erp/juridico/pericias")
        .acting_as(&fx.collaborator_a)
        .form(examination_form(fx.case_a.id))
        .await
        .assert_forbidden();
    app.delete(format!("/erp/juridico/pericias/{}", examination.id))
        .acting_as(&fx.collaborator_a)
        .await
        .assert_forbidden();
    app.post(format!("/erp/juridico/pericias/{}/prazos", examination.id))
        .acting_as(&fx.collaborator_a)
        .form(derived_deadline_form("art_465_1", "2026-09-04"))
        .await
        .assert_forbidden();

    let no_cases = member_with_permissions(&fx.firm_a, &["agenda.view"]).await?;
    app.get("/erp/juridico/audiencias-pericias")
        .acting_as(&no_cases)
        .await
        .assert_forbidden();

    app.get("/erp/juridico/audiencias-pericias").await.assert_redirect();

    Ok(())
}

#[laravel::test]
async fn another_firms_records_return_404_and_are_never_listed(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let foreign_hearing = create!(Hearing::factory() {
        firm_id: fx.case_b.firm_id,
        legal_case_id: fx.case_b.id,
        starts_at: instant("2026-12-10T13:00:00Z"),
    })
    .await?;
    let foreign_examination = create!(ExpertExamination::factory() {
        firm_id: fx.case_b.firm_id,
        legal_case_id: fx.case_b.id,
        report_due_on: Some(date("2026-12-11")),
    })
    .await?;
    let own_hearing = create!(Hearing::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        starts_at: instant("2026-12-10T13:00:00Z"),
    })
    .await?;

    app.put(format!("/erp/juridico/audiencias/{}", foreign_hearing.id))
        .acting_as(&fx.admin_a)
        .form(hearing_form(fx.case_a.id))
        .await
        .assert_not_found();
    app.delete(format!("/erp/juridico/audiencias/{}", foreign_hearing.id))
        .acting_as(&fx.admin_a)
        .await
        .assert_not_found();
    app.put(format!("/erp/juridico/pericias/{}", foreign_examination.id))
        .acting_as(&fx.admin_a)
        .form(examination_form(fx.case_a.id))
        .await
        .assert_not_found();
    app.delete(format!("/erp/juridico/pericias/{}", foreign_examination.id))
        .acting_as(&fx.admin_a)
        .await
        .assert_not_found();
    app.post(format!("/erp/juridico/pericias/{}/prazos", foreign_examination.id))
        .acting_as(&fx.admin_a)
        .form(derived_deadline_form("art_465_1", "2026-09-04"))
        .await
        .assert_not_found();

    app.post("/erp/juridico/audiencias")
        .acting_as(&fx.admin_a)
        .form(hearing_form(fx.case_b.id))
        .await
        .assert_invalid_messages(&[("legal_case_id", "Selecione um processo do escritório")]);
    app.post("/erp/juridico/pericias")
        .acting_as(&fx.admin_a)
        .form(examination_form(fx.case_b.id))
        .await
        .assert_invalid_messages(&[("legal_case_id", "Selecione um processo do escritório")]);

    let mut form = hearing_form(fx.case_a.id);
    form.push(("responsible_user_id", fx.admin_b.id.to_string()));
    app.post("/erp/juridico/audiencias")
        .acting_as(&fx.admin_a)
        .form(form)
        .await
        .assert_invalid_messages(&[("responsible_user_id", "Selecione um membro ativo do escritório")]);

    app.get("/erp/juridico/audiencias-pericias?from=2026-12-01&to=2026-12-31")
        .acting_as(&fx.admin_a)
        .await
        .assert_inertia()
        .satisfies("hearings", |rows: Vec<Value>| {
            rows.len() == 1 && rows[0]["id"] == own_hearing.id
        })
        .satisfies("examinations", |rows: Vec<Value>| rows.is_empty())
        .satisfies("cases", |rows: Vec<Value>| rows.iter().all(|c| c["id"] != fx.case_b.id));

    app.get("/erp/juridico/agenda?view=list&from=2026-12-01&to=2026-12-31")
        .acting_as(&fx.admin_a)
        .await
        .assert_inertia()
        .satisfies("items", |items: Vec<Value>| {
            ids_of(&items, "hearing") == vec![own_hearing.id] && ids_of(&items, "expert_examination").is_empty()
        });

    app.get(format!("/erp/juridico/cases/{}", fx.case_b.id))
        .acting_as(&fx.admin_a)
        .await
        .assert_not_found();

    // Firm B sees its own records and never firm A's.
    app.get("/erp/juridico/audiencias-pericias?from=2026-12-01&to=2026-12-31")
        .acting_as(&fx.admin_b)
        .await
        .assert_inertia()
        .satisfies("hearings", |rows: Vec<Value>| {
            rows.len() == 1 && rows[0]["id"] == foreign_hearing.id
        })
        .satisfies("examinations", |rows: Vec<Value>| {
            rows.len() == 1 && rows[0]["id"] == foreign_examination.id
        });

    Ok(())
}

// --- Pages -------------------------------------------------------------------------------------------------------

#[laravel::test]
async fn the_page_lists_upcoming_items_across_cases_with_filters(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let other_case = create!(LegalCase::factory() { firm_id: fx.firm_a.id }).await?;
    let conciliation = create!(Hearing::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        starts_at: instant("2026-12-10T13:00:00Z"),
    })
    .await?;
    let instruction = create!(Hearing::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: other_case.id,
        hearing_type: "instruction",
        starts_at: instant("2026-12-20T13:00:00Z"),
        status: "postponed",
    })
    .await?;
    let past = create!(Hearing::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        starts_at: instant("2026-11-01T13:00:00Z"),
    })
    .await?;
    let examination = create!(ExpertExamination::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: other_case.id,
        report_due_on: Some(date("2026-12-18")),
    })
    .await?;
    let undated = create!(ExpertExamination::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
    })
    .await?;

    app.get("/erp/juridico/audiencias-pericias?from=2026-12-01&to=2026-12-31")
        .acting_as(&fx.collaborator_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Hearings/Index")
        .equals("period.start", "2026-12-01")
        .satisfies("hearings", |rows: Vec<Value>| {
            let ids: Vec<i64> = rows.iter().filter_map(|r| r["id"].as_i64()).collect();
            ids == vec![conciliation.id, instruction.id]
                && !ids.contains(&past.id)
                && rows[0]["date"] == "2026-12-10"
                && rows[0]["start_time"] == "10:00"
                && rows[0]["case_title"] == "Ação de indenização"
        })
        .satisfies("examinations", |rows: Vec<Value>| {
            let ids: Vec<i64> = rows.iter().filter_map(|r| r["id"].as_i64()).collect();
            ids.contains(&examination.id) && ids.contains(&undated.id)
        });

    app.get(format!(
        "/erp/juridico/audiencias-pericias?from=2026-12-01&to=2026-12-31&kind=hearing&legal_case_id={}",
        other_case.id
    ))
    .acting_as(&fx.collaborator_a)
    .await
    .assert_inertia()
    .satisfies("hearings", |rows: Vec<Value>| {
        rows.len() == 1 && rows[0]["id"] == instruction.id
    })
    .satisfies("examinations", |rows: Vec<Value>| rows.is_empty());

    app.get("/erp/juridico/audiencias-pericias?from=2026-12-01&to=2026-12-31&status=postponed")
        .acting_as(&fx.collaborator_a)
        .await
        .assert_inertia()
        .satisfies("hearings", |rows: Vec<Value>| {
            rows.len() == 1 && rows[0]["id"] == instruction.id
        });

    Ok(())
}

#[laravel::test]
async fn the_case_dossier_shows_its_hearings_and_examinations(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let other_case = create!(LegalCase::factory() { firm_id: fx.firm_a.id }).await?;
    let hearing = create!(Hearing::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
    })
    .await?;
    create!(Hearing::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: other_case.id,
    })
    .await?;
    let examination = create!(ExpertExamination::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        fee_cents: Some(250_000),
    })
    .await?;

    app.get(format!("/erp/juridico/cases/{}", fx.case_a.id))
        .acting_as(&fx.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Cases/Show")
        .equals("court_events.can_manage", true)
        .equals("court_events.can_create_deadlines", true)
        .satisfies("court_events.hearings", |rows: Vec<Value>| {
            rows.len() == 1 && rows[0]["id"] == hearing.id
        })
        .satisfies("court_events.examinations", |rows: Vec<Value>| {
            rows.len() == 1 && rows[0]["id"] == examination.id && rows[0]["fee_cents"] == 250_000
        })
        .satisfies("court_events.derived_rules", |rules: Vec<Value>| {
            rules
                .iter()
                .any(|r| r["code"] == "art_465_1" && r["legal_basis"] == "Art. 465 §1º CPC")
                && rules
                    .iter()
                    .any(|r| r["code"] == "art_477_1" && r["legal_basis"] == "Art. 477 §1º CPC")
        });

    app.get(format!("/erp/juridico/cases/{}", fx.case_a.id))
        .acting_as(&fx.collaborator_a)
        .await
        .assert_inertia()
        .equals("court_events.can_manage", false);

    Ok(())
}

// --- Agenda integration ------------------------------------------------------------------------------------------

#[laravel::test]
async fn hearings_and_examinations_appear_on_the_agenda_week_and_list_views(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let hearing = create!(Hearing::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        responsible_user_id: Some(fx.collaborator_a.id),
        // 23:30 in São Paulo on Thu 03/12/2026.
        starts_at: instant("2026-12-04T02:30:00Z"),
    })
    .await?;
    let cancelled = create!(Hearing::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        starts_at: instant("2026-12-02T13:00:00Z"),
        status: "cancelled",
    })
    .await?;
    let examination = create!(ExpertExamination::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        examination_at: Some(instant("2026-12-01T17:00:00Z")),
        report_due_on: Some(date("2026-12-05")),
    })
    .await?;
    let concluded = create!(ExpertExamination::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        report_due_on: Some(date("2026-12-05")),
        status: "concluded",
    })
    .await?;

    app.get("/erp/juridico/agenda?view=week&week=2026-12-03")
        .acting_as(&fx.collaborator_a)
        .await
        .assert_inertia()
        .satisfies("items", |items: Vec<Value>| {
            let hearing_ok = items.iter().any(|i| {
                i["kind"] == "hearing"
                    && i["id"] == hearing.id
                    && i["date"] == "2026-12-03"
                    && i["start_time"] == "23:30"
                    && i["title"] == "Audiência de conciliação/mediação"
                    && i["case_title"] == "Ação de indenização"
            });
            let exam_dates: Vec<(&str, &str)> = items
                .iter()
                .filter(|i| i["kind"] == "expert_examination" && i["id"] == examination.id)
                .map(|i| {
                    (
                        i["examination_event"].as_str().unwrap_or(""),
                        i["date"].as_str().unwrap_or(""),
                    )
                })
                .collect();
            hearing_ok
                && exam_dates == vec![("examination", "2026-12-01"), ("report_due", "2026-12-05")]
                && !ids_of(&items, "hearing").contains(&cancelled.id)
                && !ids_of(&items, "expert_examination").contains(&concluded.id)
        });

    app.get("/erp/juridico/agenda?view=list&from=2026-12-01&to=2026-12-07")
        .acting_as(&fx.collaborator_a)
        .await
        .assert_inertia()
        .satisfies("items", |items: Vec<Value>| {
            let dates: Vec<&str> = items.iter().map(|i| i["date"].as_str().unwrap_or("")).collect();
            dates.windows(2).all(|w| w[0] <= w[1])
                && ids_of(&items, "hearing") == vec![hearing.id]
                && ids_of(&items, "expert_examination") == vec![examination.id, examination.id]
        });

    // "Minhas tarefas" filters by the responsible member; other areas never show case events.
    app.get("/erp/juridico/agenda?view=list&from=2026-12-01&to=2026-12-07&assignee=me")
        .acting_as(&fx.collaborator_a)
        .await
        .assert_inertia()
        .satisfies("items", |items: Vec<Value>| {
            ids_of(&items, "hearing") == vec![hearing.id] && ids_of(&items, "expert_examination").is_empty()
        });
    app.get("/erp/crm/agenda?view=list&from=2026-12-01&to=2026-12-07")
        .acting_as(&fx.collaborator_a)
        .await
        .assert_inertia()
        .satisfies("items", |items: Vec<Value>| {
            ids_of(&items, "hearing").is_empty() && ids_of(&items, "expert_examination").is_empty()
        });

    let no_cases = member_with_permissions(&fx.firm_a, &["agenda.view"]).await?;
    app.get("/erp/juridico/agenda?view=list&from=2026-12-01&to=2026-12-07")
        .acting_as(&no_cases)
        .await
        .assert_inertia()
        .satisfies("items", |items: Vec<Value>| {
            ids_of(&items, "hearing").is_empty() && ids_of(&items, "expert_examination").is_empty()
        });

    Ok(())
}

// --- Derived deadlines -------------------------------------------------------------------------------------------

fn derived_deadline_form(rule: &str, trigger_date: &str) -> Vec<(&'static str, String)> {
    vec![
        ("rule", rule.to_string()),
        ("title", "Quesitos e assistente técnico".to_string()),
        ("trigger_kind", "availability".to_string()),
        ("trigger_date", trigger_date.to_string()),
        ("soft_offset_days", "2".to_string()),
    ]
}

#[laravel::test]
async fn art_465_deadline_is_created_through_the_engine(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let examination = create!(ExpertExamination::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        appointment_order_date: Some(date("2026-09-01")),
    })
    .await?;

    let mut form = derived_deadline_form("art_465_1", "2026-09-04");
    form.push(("assignee_id", fx.collaborator_a.id.to_string()));
    app.post(format!("/erp/juridico/pericias/{}/prazos", examination.id))
        .acting_as(&fx.admin_a)
        .form(form)
        .await
        .assert_redirect();

    // Art. 465 §1º CPC: 15 days from the intimation of the appointment order, counted in business days
    // (Art. 219). The intimation was made available on Fri 04/09/2026; Mon 07/09 is a national holiday
    // (Lei 662/1949), so publication is Tue 08/09 (Art. 224 §2º) and the 15th business day is Tue 29/09/2026.
    // The internal target is 2 business days earlier, Fri 25/09/2026. Same scenario as tests/deadlines.rs.
    let deadline = Deadline::query()
        .filter(Deadline::legal_case_id.eq(fx.case_a.id))
        .first()
        .await?
        .expect("derived deadline stored");
    assert_eq!(deadline.firm_id, fx.firm_a.id);
    assert_eq!(deadline.kind, "procedural");
    assert_eq!(deadline.title, "Quesitos e assistente técnico (Art. 465 §1º CPC)");
    assert_eq!(deadline.length, Some(15));
    assert_eq!(deadline.trigger_date, Some(date("2026-09-04")));
    assert_eq!(deadline.publication_date, Some(date("2026-09-08")));
    assert_eq!(deadline.fatal_deadline, date("2026-09-29"));
    assert_eq!(deadline.soft_deadline, date("2026-09-25"));
    assert_eq!(deadline.court_ref.as_deref(), Some("8.26"));
    assert_eq!(deadline.assignee_id, Some(fx.collaborator_a.id));
    let calculation = deadline.calculation.expect("calculation stored");
    assert_eq!(calculation["rule_version"], app::support::deadlines::RULE_VERSION);
    assert!(calculation["trail"].as_array().is_some_and(|t| !t.is_empty()));

    app.assert_database_has(
        "activity_log",
        json!({ "action": "deadline.created", "subject_id": deadline.id }),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({
            "action": "expert_examination.deadline_created",
            "subject_id": examination.id,
            "metadata": {
                "legal_case_id": fx.case_a.id,
                "deadline_id": deadline.id,
                "rule": "art_465_1",
                "legal_basis": "Art. 465 §1º CPC",
            },
        }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn art_477_deadline_supports_doubling_and_keeps_its_citation(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let examination = create!(ExpertExamination::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        status: "report_filed",
    })
    .await?;

    // Art. 477 §1º CPC: 15 days to comment on the report, doubled for the Fazenda Pública (Art. 183) when the user
    // chooses it. Published Mon 02/03/2026, 30 business days. The case is at TJSP (8.26), whose seeded calendar
    // (#25, Provimento CSM nº 2.813/2025) skips Quinta-feira Santa 02/04 and Sexta-feira da Paixão 03/04, so the
    // fatal date is Wed 15/04/2026 (13/04/2026 on the national calendar alone).
    app.post(format!("/erp/juridico/pericias/{}/prazos", examination.id))
        .acting_as(&fx.admin_a)
        .form([
            ("rule", "art_477_1".to_string()),
            ("title", "Manifestação sobre o laudo — Art. 477 §1º CPC".to_string()),
            ("trigger_kind", "publication".to_string()),
            ("trigger_date", "2026-03-02".to_string()),
            ("doubled_reason", "public_treasury".to_string()),
            ("soft_offset_days", "0".to_string()),
        ])
        .await
        .assert_redirect();

    let deadline = Deadline::query()
        .filter(Deadline::legal_case_id.eq(fx.case_a.id))
        .first()
        .await?
        .expect("derived deadline stored");
    assert_eq!(deadline.title, "Manifestação sobre o laudo — Art. 477 §1º CPC");
    assert_eq!(deadline.length, Some(15));
    assert_eq!(deadline.fatal_deadline, date("2026-04-15"));

    app.post(format!("/erp/juridico/pericias/{}/prazos", examination.id))
        .acting_as(&fx.admin_a)
        .form([("rule", "art_999".to_string()), ("soft_offset_days", "2".to_string())])
        .await
        .assert_invalid_messages(&[
            ("rule", "Selecione um prazo válido"),
            ("title", "Informe o título do prazo"),
            ("trigger_kind", "Selecione o marco inicial"),
            ("trigger_date", "Informe a data da intimação"),
        ]);

    Ok(())
}

#[laravel::test]
async fn a_firm_without_cases_gets_an_empty_page(app: Application) -> laravel::Result<()> {
    seed(&app).await?;
    let empty_firm = create!(Firm::factory() {
        name: "Escritório Novo",
        slug: "escritorio-novo",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("seeded profile");
    let admin = User::factory().create().await?;
    add_member(&empty_firm, &admin, admin_profile.id).await?;

    app.get("/erp/juridico/audiencias-pericias")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .satisfies("hearings", |rows: Vec<Value>| rows.is_empty())
        .satisfies("examinations", |rows: Vec<Value>| rows.is_empty())
        .satisfies("cases", |rows: Vec<Value>| rows.is_empty());

    Ok(())
}

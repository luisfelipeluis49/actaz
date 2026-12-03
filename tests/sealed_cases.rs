//! Sealed cases (#28): Art. 189 CPC ("§ 1º O direito de consultar os autos de processo que tramite em segredo de
//! justiça e de pedir certidões de seus atos é restrito às partes e aos seus procuradores.").
//!
//! A sealed case is visible only to its allow-list; everyone else gets 404 everywhere and never sees it listed.
//! Its free text is encrypted at rest, and nothing about it leaks into errors, activity metadata or LLM paths.

use app::models::legal_case::{CaseText, SEALED_TITLE};
use app::models::{ActivityLog, Appointment, CaseMember, Deadline, Firm, FirmUser, LegalCase, Profile, Task, User};
use app::seeders;
use app::support::cnj::CnjNumber;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

const TITLE: &str = "Guarda do menor Joaquim";
const CNJ: &str = "1000123-35.2024.8.26.0100";
const CNJ_DIGITS: &str = "10001233520248260100";
const SUBJECT: &str = "Guarda e alimentos";
const OPPOSING: &str = "Genitora Beatriz";
const DESCRIPTION: &str = "Relatório psicossocial sigiloso";
const SECRETS: [&str; 5] = [TITLE, CNJ, SUBJECT, OPPOSING, DESCRIPTION];

struct Fixture {
    firm_a: Firm,
    admin_a: User,
    /// Autonomous lawyer: `law.cases.view` and `law.cases.manage`, but not on the allow-list.
    outsider: User,
    admin_b: User,
    sealed: LegalCase,
}

async fn fixture(app: &Application) -> laravel::Result<Fixture> {
    app.seed(seeders::database).await;

    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = user_by_email("admin@gammarogoncalves.com.br").await?;
    let outsider = user_by_email("autonomo@gammarogoncalves.com.br").await?;

    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_b = create!(User::factory() { email: "admin-b@outro.com.br" }).await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: profile("Administrator").await?.id,
        active: true,
    })
    .await?;

    let mut sealed = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: TITLE,
        case_number: CNJ,
        subject: SUBJECT,
        opposing_party: OPPOSING,
        description: DESCRIPTION,
    })
    .await?;
    sealed.seal(admin_a.id).await?;

    Ok(Fixture {
        firm_a,
        admin_a,
        outsider,
        admin_b,
        sealed,
    })
}

async fn user_by_email(email: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .expect("seeded user"))
}

async fn profile(name: &str) -> laravel::Result<Profile> {
    Ok(Profile::query()
        .filter(Profile::name.eq(name))
        .first()
        .await?
        .expect("seeded profile"))
}

fn assert_no_secret(body: &str) {
    for secret in SECRETS {
        assert!(!body.contains(secret), "response leaked a sealed value");
    }
}

fn case_form(title: &str, sealed: bool) -> Vec<(&'static str, String)> {
    let mut form = vec![
        ("case_type", "judicial".to_string()),
        ("title", title.to_string()),
        ("status", "active".to_string()),
        ("case_number", CNJ_DIGITS.to_string()),
        ("subject", SUBJECT.to_string()),
        ("opposing_party", OPPOSING.to_string()),
        ("description", DESCRIPTION.to_string()),
    ];
    if sealed {
        form.push(("is_sealed", "1".to_string()));
    }
    form
}

#[derive(Debug, db::FromRow)]
struct RawCase {
    title: String,
    case_number: Option<String>,
    subject: Option<String>,
    opposing_party: Option<String>,
    description: Option<String>,
    sealed_text: Option<String>,
}

/// The raw stored columns of a sealed case, as the database holds them.
async fn raw_columns(case_id: i64) -> laravel::Result<String> {
    let row: Option<RawCase> = db::query!(
        "SELECT title, case_number, subject, opposing_party, description, sealed_text FROM legal_cases WHERE id = {case_id}"
    )
    .select_one_as()
    .await?;
    let row = row.expect("case row");
    assert_eq!(row.title, SEALED_TITLE);
    assert!(row.case_number.is_none() && row.subject.is_none());
    assert!(row.opposing_party.is_none() && row.description.is_none());
    assert!(row.sealed_text.is_some(), "ciphertext stored");
    Ok(format!("{row:?}"))
}

#[laravel::test]
async fn sealing_from_the_form_encrypts_the_text_and_fills_the_allow_list(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let mut form = case_form("Inventário sigiloso", true);
    form.push(("responsible_user_id", f.outsider.id.to_string()));

    app.post("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .form(form)
        .await
        .assert_redirect();

    let created = LegalCase::query()
        .filter(LegalCase::firm_id.eq(f.firm_a.id) & LegalCase::id.ne(f.sealed.id) & LegalCase::is_sealed.eq(true))
        .first()
        .await?
        .expect("sealed case");
    assert_eq!(created.title, SEALED_TITLE);
    assert_eq!(created.text().title, "Inventário sigiloso");
    assert_eq!(created.text().case_number.as_deref(), Some(CNJ));

    let raw = raw_columns(created.id).await?;
    assert!(!raw.contains("Inventário sigiloso"));
    assert_no_secret(&raw);

    assert!(CaseMember::is_member(created.id, f.admin_a.id).await?);
    assert!(
        CaseMember::is_member(created.id, f.outsider.id).await?,
        "responsible lawyer added"
    );
    app.assert_database_has(
        "activity_log",
        json!({ "action": "legal_case.sealed", "subject_id": created.id, "metadata": {} }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn encryption_at_rest_leaves_no_plaintext_in_any_column(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;

    let raw = raw_columns(f.sealed.id).await?;
    assert_no_secret(&raw);
    assert!(!raw.contains(CNJ_DIGITS));

    let id = f.sealed.id;
    let index: Option<String> = db::query!("SELECT case_number_index FROM legal_cases WHERE id = {id}")
        .scalar()
        .await?;
    let index = index.expect("blind index");
    assert_eq!(index.len(), 64);
    assert!(!index.contains(CNJ_DIGITS));

    let reloaded = LegalCase::find_or_fail(f.sealed.id).await?;
    assert_eq!(
        reloaded.text(),
        CaseText {
            title: TITLE.into(),
            case_number: Some(CNJ.into()),
            subject: Some(SUBJECT.into()),
            opposing_party: Some(OPPOSING.into()),
            description: Some(DESCRIPTION.into()),
        }
    );
    assert_no_secret(&format!("{reloaded:?}"));

    Ok(())
}

#[laravel::test]
async fn members_see_the_real_text_and_find_it_by_cnj_number(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;

    app.get("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("cases.data", 1)
        .equals("cases.data.0.title", TITLE)
        .equals("cases.data.0.is_sealed", true);

    app.get(format!("/erp/juridico/processos?q={CNJ_DIGITS}"))
        .acting_as(&f.admin_a)
        .await
        .assert_inertia()
        .has_count("cases.data", 1);

    app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("legal_case.title", TITLE)
        .equals("legal_case.description", DESCRIPTION)
        .equals("legal_case.is_sealed", true)
        .equals("confidentiality.is_sealed", true)
        .has_count("confidentiality.members", 1);

    let number = CnjNumber::parse(CNJ_DIGITS).expect("valid");
    let found = LegalCase::find_visible_by_cnj(f.admin_a.id, f.firm_a.id, &number).await?;
    assert_eq!(found.map(|c| c.id), Some(f.sealed.id));
    let hidden = LegalCase::find_visible_by_cnj(f.outsider.id, f.firm_a.id, &number).await?;
    assert!(hidden.is_none());

    Ok(())
}

#[laravel::test]
async fn non_members_get_404_and_never_see_the_case_in_the_registry(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Processo comum",
    })
    .await?;

    let index = app.get("/erp/juridico/processos").acting_as(&f.outsider).await;
    assert_no_secret(&index.text());
    assert!(!index.text().contains(SEALED_TITLE));
    index
        .assert_ok()
        .assert_inertia()
        .has_count("cases.data", 1)
        .equals("cases.data.0.title", "Processo comum")
        .equals("cases.total", 1);

    for q in [CNJ_DIGITS, "sigiloso", "Joaquim"] {
        app.get(format!("/erp/juridico/processos?q={q}"))
            .acting_as(&f.outsider)
            .await
            .assert_inertia()
            .has_count("cases.data", 0);
    }

    for path in [
        format!("/erp/juridico/cases/{}", f.sealed.id),
        format!("/erp/juridico/cases/{}/editar", f.sealed.id),
    ] {
        let response = app.get(path).acting_as(&f.outsider).await;
        assert_no_secret(&response.text());
        response.assert_not_found();
    }

    let response = app
        .put(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.outsider)
        .form(case_form("Tentativa", false))
        .await;
    assert_no_secret(&response.text());
    response.assert_not_found();
    assert_eq!(LegalCase::find_or_fail(f.sealed.id).await?.text().title, TITLE);

    app.post(format!("/erp/juridico/cases/{}/membros", f.sealed.id))
        .acting_as(&f.outsider)
        .form([("user_id", f.outsider.id.to_string())])
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn other_firms_never_see_a_sealed_case(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    CaseMember::add(f.firm_a.id, f.sealed.id, f.admin_b.id, None).await?;

    let response = app
        .get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.admin_b)
        .await;
    assert_no_secret(&response.text());
    response.assert_not_found();

    app.post(format!("/erp/juridico/cases/{}/membros", f.sealed.id))
        .acting_as(&f.admin_a)
        .form([("user_id", f.admin_b.id.to_string())])
        .from("/erp/juridico/processos")
        .await
        .assert_redirect_back_with_errors(&["user_id"]);

    Ok(())
}

#[laravel::test]
async fn deadlines_of_sealed_cases_are_hidden_from_non_members(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let deadline = create!(Deadline::factory() {
        firm_id: f.firm_a.id,
        legal_case_id: f.sealed.id,
        title: "Prazo sigiloso",
    })
    .await?;

    let list = app.get("/erp/juridico/prazos").acting_as(&f.outsider).await;
    assert_no_secret(&list.text());
    assert!(!list.text().contains("Prazo sigiloso"));
    list.assert_ok()
        .assert_inertia()
        .has_count("deadlines", 0)
        .has_count("cases", 0);

    app.get(format!("/erp/juridico/prazos?legal_case_id={}", f.sealed.id))
        .acting_as(&f.outsider)
        .await
        .assert_inertia()
        .has_count("deadlines", 0);

    app.get("/erp/juridico/prazos/novo")
        .acting_as(&f.outsider)
        .await
        .assert_inertia()
        .has_count("cases", 0);

    app.post("/erp/juridico/prazos")
        .acting_as(&f.outsider)
        .form([
            ("legal_case_id", f.sealed.id.to_string()),
            ("title", "Contestação".to_string()),
            ("kind", "procedural".to_string()),
            ("trigger_kind", "availability".to_string()),
            ("trigger_date", "2026-03-02".to_string()),
            ("length", "15".to_string()),
            ("unit", "business_days".to_string()),
            ("soft_offset_days", "2".to_string()),
        ])
        .await
        .assert_not_found();

    let preview = app
        .get(format!(
            "/erp/juridico/prazos/calculo?legal_case_id={}&kind=procedural&trigger_kind=availability&trigger_date=2026-03-02&length=15&unit=business_days",
            f.sealed.id
        ))
        .acting_as(&f.outsider)
        .await;
    assert_no_secret(&preview.text());
    preview.assert_not_found();

    app.post(format!("/erp/juridico/prazos/{}/conclusao", deadline.id))
        .acting_as(&f.outsider)
        .await
        .assert_not_found();
    assert!(Deadline::find_or_fail(deadline.id).await?.completed_at.is_none());

    app.get("/erp/juridico/prazos")
        .acting_as(&f.admin_a)
        .await
        .assert_inertia()
        .has_count("deadlines", 1)
        .equals("deadlines.0.case_title", TITLE)
        .equals("deadlines.0.case_number", CNJ)
        .has_count("cases", 1)
        .equals("cases.0.court_ref", "8.26");

    Ok(())
}

#[laravel::test]
async fn a_sealed_cases_deadline_keeps_the_court_from_its_encrypted_cnj_number(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture(&app).await?;

    app.get(format!(
        "/erp/juridico/prazos/calculo?legal_case_id={}&kind=procedural&trigger_kind=availability&trigger_date=2026-03-02&length=15&unit=business_days",
        f.sealed.id
    ))
    .acting_as(&f.admin_a)
    .await
    .assert_ok()
    .assert_json_path("court_ref", "8.26");

    Ok(())
}

#[laravel::test]
async fn the_agenda_hides_items_linked_to_sealed_cases(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let task = create!(Task::factory() {
        firm_id: f.firm_a.id,
        legal_case_id: f.sealed.id,
        title: "Tarefa sigilosa",
        due_on: today,
    })
    .await?;
    let appointment = create!(Appointment::factory() {
        firm_id: f.firm_a.id,
        legal_case_id: f.sealed.id,
        title: "Reunião sigilosa",
    })
    .await?;
    create!(Deadline::factory() {
        firm_id: f.firm_a.id,
        legal_case_id: f.sealed.id,
        title: "Prazo sigiloso",
        soft_deadline: today,
        fatal_deadline: today,
    })
    .await?;

    let agenda = app.get("/erp/juridico/agenda?view=list").acting_as(&f.outsider).await;
    let body = agenda.text();
    assert_no_secret(&body);
    for title in ["Tarefa sigilosa", "Reunião sigilosa", "Prazo sigiloso"] {
        assert!(!body.contains(title), "agenda leaked {title}");
    }
    agenda
        .assert_ok()
        .assert_inertia()
        .has_count("tasks", 0)
        .has_count("items", 0)
        .has_count("cases", 0);

    app.put(format!("/erp/agenda/tasks/{}", task.id))
        .acting_as(&f.outsider)
        .form([("title", "x"), ("area", "law"), ("priority", "normal")])
        .await
        .assert_not_found();
    app.delete(format!("/erp/agenda/appointments/{}", appointment.id))
        .acting_as(&f.outsider)
        .await
        .assert_not_found();
    app.patch(format!("/erp/agenda/tasks/{}/status", task.id))
        .acting_as(&f.outsider)
        .form([("status", "done")])
        .await
        .assert_not_found();

    app.post("/erp/agenda/tasks")
        .acting_as(&f.outsider)
        .form([
            ("title", "Vincular".to_string()),
            ("area", "law".to_string()),
            ("priority", "normal".to_string()),
            ("legal_case_id", f.sealed.id.to_string()),
        ])
        .from("/erp/juridico/processos")
        .await
        .assert_redirect_back_with_errors(&["legal_case_id"]);

    app.get("/erp/juridico/agenda?view=list")
        .acting_as(&f.admin_a)
        .await
        .assert_inertia()
        .has_count("tasks", 1)
        .has_count("cases", 1)
        .equals("cases.0.title", TITLE);

    Ok(())
}

#[laravel::test]
async fn a_member_without_sealed_manage_edits_without_unsealing(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    CaseMember::add(f.firm_a.id, f.sealed.id, f.outsider.id, Some(f.admin_a.id)).await?;

    // The form has no `is_sealed` for this user, so nothing is submitted for it...
    let mut form = case_form("Guarda — novo título", false);
    form.retain(|(k, _)| *k != "description");
    form.push(("description", "Nova anotação sigilosa".to_string()));
    app.put(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.outsider)
        .form(form)
        .await
        .assert_redirect();

    let case = LegalCase::find_or_fail(f.sealed.id).await?;
    assert!(case.is_sealed);
    assert_eq!(case.text().title, "Guarda — novo título");
    let raw = raw_columns(case.id).await?;
    assert!(!raw.contains("novo título") && !raw.contains("Nova anotação"));

    let logs = ActivityLog::query()
        .filter(ActivityLog::subject_type.eq("LegalCase") & ActivityLog::subject_id.eq(case.id))
        .get()
        .await?;
    let updated = logs
        .iter()
        .find(|l| l.action == "legal_case.updated")
        .expect("update logged");
    assert_eq!(updated.metadata, json!({ "fields": ["title", "description"] }));
    for log in &logs {
        let metadata = log.metadata.to_string();
        assert_no_secret(&metadata);
        assert!(!metadata.contains("novo título") && !metadata.contains("Nova anotação"));
    }
    assert!(!logs.iter().any(|l| l.action == "legal_case.unsealed"));

    Ok(())
}

#[laravel::test]
async fn unsealing_restores_plain_columns_and_keeps_the_allow_list(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;

    // Unsealing goes through lifting the secrecy and confirming the release (#105, #81 F6).
    app.post(format!("/erp/juridico/cases/{}/levantamento-sigilo", f.sealed.id))
        .acting_as(&f.admin_a)
        .form([
            ("lifted_on", "2026-11-30"),
            ("decision", "Decisão que levantou o sigilo"),
        ])
        .await
        .assert_redirect();
    app.post(format!("/erp/juridico/cases/{}/liberacao", f.sealed.id))
        .acting_as(&f.admin_a)
        .form([("confirm", "1")])
        .await
        .assert_redirect();

    let case = LegalCase::find_or_fail(f.sealed.id).await?;
    assert!(!case.is_sealed);
    assert!(case.sealed_text.is_none());
    assert_eq!(case.title, TITLE);
    assert_eq!(case.case_number.as_deref(), Some(CNJ));
    assert!(CaseMember::is_member(case.id, f.admin_a.id).await?);
    app.assert_database_has(
        "activity_log",
        json!({ "action": "legal_case.unsealed", "subject_id": case.id, "metadata": {} }),
    )
    .await;

    app.get(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(&f.outsider)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn the_allow_list_is_managed_with_the_sealed_manage_permission(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let path = format!("/erp/juridico/cases/{}/membros", f.sealed.id);

    app.post(&path)
        .acting_as(&f.admin_a)
        .form([("user_id", f.outsider.id.to_string())])
        .await
        .assert_redirect();
    app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.outsider)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("confidentiality.can_manage_members", false)
        .has_count("confidentiality.members", 2);

    // A member without `law.cases.sealed.manage` sees the list but cannot change it.
    app.delete(format!("{path}/{}", f.admin_a.id))
        .acting_as(&f.outsider)
        .await
        .assert_forbidden();

    app.delete(format!("{path}/{}", f.outsider.id))
        .acting_as(&f.admin_a)
        .await
        .assert_redirect();
    app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.outsider)
        .await
        .assert_not_found();

    // The last member cannot be removed, so the case never becomes unreachable.
    app.delete(format!("{path}/{}", f.admin_a.id))
        .acting_as(&f.admin_a)
        .from("/erp/juridico/processos")
        .await
        .assert_redirect_back_with_errors(&["user_id"]);
    assert!(CaseMember::is_member(f.sealed.id, f.admin_a.id).await?);

    let logs = ActivityLog::query()
        .filter(ActivityLog::action.eq("legal_case.member_added"))
        .get()
        .await?;
    assert_eq!(logs[0].metadata, json!({ "user_id": f.outsider.id }));

    Ok(())
}

#[laravel::test]
async fn partners_with_sealed_manage_see_every_sealed_case(app: Application) -> laravel::Result<()> {
    // Owner decision (2026-12-03): the sócios supervise every case and professional secrecy is shared inside the
    // firm, so holders of `law.cases.sealed.manage` see sealed cases without being on the allow-list.
    let f = fixture(&app).await?;
    let partner = create!(User::factory() { email: "socia@gammarogoncalves.com.br" }).await?;
    create!(FirmUser {
        firm_id: f.firm_a.id,
        user_id: partner.id,
        profile_id: profile("Administrator").await?.id,
        active: true,
    })
    .await?;
    assert!(!CaseMember::is_member(f.sealed.id, partner.id).await?);

    let response = app
        .get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&partner)
        .await;
    response.assert_ok();
    let listed = LegalCase::query()
        .filter(LegalCase::visible_to(partner.id, f.firm_a.id) & LegalCase::id.eq(f.sealed.id))
        .exists()
        .await?;
    assert!(listed);

    app.post(format!("/erp/juridico/cases/{}/membros", f.sealed.id))
        .acting_as(&partner)
        .form([("user_id", partner.id.to_string())])
        .await
        .assert_redirect();
    assert!(CaseMember::is_member(f.sealed.id, partner.id).await?);

    // An inactive partner, or another firm's administrator, still gets 404.
    let former = create!(User::factory() { email: "ex-socio@gammarogoncalves.com.br" }).await?;
    create!(FirmUser {
        firm_id: f.firm_a.id,
        user_id: former.id,
        profile_id: profile("Administrator").await?.id,
        active: false,
    })
    .await?;
    let hidden = LegalCase::query()
        .filter(LegalCase::visible_to(former.id, f.firm_a.id) & LegalCase::id.eq(f.sealed.id))
        .exists()
        .await?;
    assert!(!hidden);
    app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.admin_b)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn only_sealed_managers_may_seal_a_case(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;

    app.get("/erp/juridico/processos/novo")
        .acting_as(&f.outsider)
        .await
        .assert_inertia()
        .equals("can_manage_sealed", false);
    app.post("/erp/juridico/processos")
        .acting_as(&f.outsider)
        .form(case_form("Tentativa de sigilo", true))
        .await
        .assert_redirect();

    let case = LegalCase::query()
        .filter(LegalCase::title.eq("Tentativa de sigilo"))
        .first()
        .await?
        .expect("created unsealed");
    assert!(!case.is_sealed);

    Ok(())
}

#[laravel::test]
async fn sealed_text_is_not_flashed_as_old_input(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let mut form = case_form(TITLE, true);
    form.retain(|(k, _)| *k != "status");
    form.push(("status", "invalid".to_string()));

    app.put(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.admin_a)
        .form(form)
        .from("/erp/juridico/processos")
        .await
        .assert_redirect_back_with_errors(&["status"])
        .assert_session_missing_input("title")
        .assert_session_missing_input("description")
        .assert_session_missing_input("opposing_party");

    Ok(())
}

#[laravel::test]
async fn the_blind_index_differs_between_firms(_app: Application) -> laravel::Result<()> {
    let number = CnjNumber::parse(CNJ).expect("valid");
    let a = app::support::blind_index::cnj_index(1, &number)?;
    let b = app::support::blind_index::cnj_index(2, &number)?;
    assert_ne!(a, b);
    assert_eq!(
        a,
        app::support::blind_index::cnj_index(1, &CnjNumber::parse(CNJ_DIGITS).expect("valid"))?
    );

    Ok(())
}

/// Structural guard: the LLM paths (`src/services/agents`, the website assistant) must not be able to reach case
/// or credential data. If one ever needs case context, it must go through a reviewed, sealed-aware function first.
#[test]
fn llm_paths_cannot_reach_case_or_credential_data() {
    let sources = [
        (
            "src/services/agents/mod.rs",
            include_str!("../src/services/agents/mod.rs"),
        ),
        (
            "src/services/agents/gemini.rs",
            include_str!("../src/services/agents/gemini.rs"),
        ),
        (
            "src/services/site_assistant.rs",
            include_str!("../src/services/site_assistant.rs"),
        ),
    ];
    let forbidden = [
        "LegalCase",
        "legal_case",
        "CaseText",
        "CaseMember",
        "case_members",
        "CourtCredential",
        "court_credential",
        "crypt::",
        "Deadline",
        "Task",
        "Appointment",
    ];
    for (path, source) in sources {
        for word in forbidden {
            assert!(
                !source.contains(word),
                "{path} references {word}: LLM paths must not see case data (#28)"
            );
        }
    }

    let services = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src/services/agents"))
        .expect("agents dir")
        .count();
    assert_eq!(services, 2, "new file in src/services/agents: add it to this guard");
}

#[laravel::test]
async fn the_key_rotation_command_rewrites_sealed_text_and_indexes(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let id = f.sealed.id;
    let before: Option<String> = db::query!("SELECT sealed_text FROM legal_cases WHERE id = {id}")
        .scalar()
        .await?;

    app.command("sealed:rotate-keys").await.assert_successful();

    let after: Option<String> = db::query!("SELECT sealed_text FROM legal_cases WHERE id = {id}")
        .scalar()
        .await?;
    // Under the current key the framework keeps the ciphertext; values under APP_PREVIOUS_KEYS are re-encrypted...
    assert_eq!(before, after);
    let case = LegalCase::find_or_fail(id).await?;
    assert_eq!(case.text().title, TITLE);
    let number = CnjNumber::parse(CNJ).expect("valid");
    assert!(
        LegalCase::find_visible_by_cnj(f.admin_a.id, f.firm_a.id, &number)
            .await?
            .is_some()
    );
    assert_no_secret(&raw_columns(id).await?);

    Ok(())
}

//! Case registry and dossier (#23): CRUD, validation (CNJ check digits, Res. CNJ 65/2008 Anexo VIII),
//! permissions, and tenant isolation.

use app::models::{ActivityLog, Contact, Deadline, Firm, FirmUser, LegalCase, Profile, Task, User};
use app::seeders;
use laravel::model::create;
use laravel::testing::prelude::*;

struct Fixture {
    firm_a: Firm,
    firm_b: Firm,
    admin_a: User,
    admin_b: User,
    collaborator_a: User,
}

async fn fixture(app: &Application) -> laravel::Result<Fixture> {
    app.seed(seeders::database).await;

    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = user_by_email("admin@gammarogoncalves.com.br").await?;
    let collaborator_a = user_by_email("colaborador@gammarogoncalves.com.br").await?;

    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_b = create!(User::factory() {
        name: "Admin B",
        email: "admin-b@outro.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: profile("Administrator").await?.id,
        active: true,
    })
    .await?;

    Ok(Fixture {
        firm_a,
        firm_b,
        admin_a,
        admin_b,
        collaborator_a,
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

async fn member_without_permissions(firm: &Firm) -> laravel::Result<User> {
    let empty_profile = Profile::factory().create().await?;
    let user = User::factory().create().await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: user.id,
        profile_id: empty_profile.id,
        active: true,
    })
    .await?;
    Ok(user)
}

fn judicial_form(title: &str) -> Vec<(&'static str, String)> {
    vec![
        ("case_type", "judicial".into()),
        ("title", title.into()),
        ("status", "active".into()),
        ("case_number", "10001233520248260100".into()),
        ("court", "TJSP".into()),
        ("court_unit", "2ª Vara Cível".into()),
        ("district", "Foro Central Cível".into()),
        ("state", "SP".into()),
        ("instance", "first".into()),
        ("phase", "knowledge".into()),
        ("practice_area", "direito-empresarial".into()),
        ("opposing_party", "Empresa Ré Ltda.".into()),
        ("cause_value", "1.234,56".into()),
        ("opened_on", "2024-03-15".into()),
        ("description", "Ação de cobrança.".into()),
    ]
}

fn with(mut form: Vec<(&'static str, String)>, key: &'static str, value: &str) -> Vec<(&'static str, String)> {
    form.retain(|(k, _)| *k != key);
    form.push((key, value.to_string()));
    form
}

#[laravel::test]
async fn guests_are_redirected_to_login(app: Application) -> laravel::Result<()> {
    app.get("/erp/juridico/processos").await.assert_redirect();

    Ok(())
}

#[laravel::test]
async fn index_lists_only_the_current_firms_cases(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Processo do Escritório A",
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: f.firm_b.id,
        title: "Processo Sigiloso B",
    })
    .await?;

    app.get("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Cases/Index")
        .has_count("cases.data", 1)
        .equals("cases.data.0.title", "Processo do Escritório A")
        .equals("cases.total", 1);

    app.get("/erp/juridico/processos")
        .acting_as(&f.admin_b)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("cases.data", 1)
        .equals("cases.data.0.title", "Processo Sigiloso B");

    Ok(())
}

#[laravel::test]
async fn index_searches_by_cnj_number_title_and_client_name(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let client = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Maria Cliente",
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Cobrança contratual",
        case_number: "1000123-35.2024.8.26.0100",
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Reclamação trabalhista",
        contact_id: client.id,
    })
    .await?;
    let other_client = create!(Contact::factory() {
        firm_id: f.firm_b.id,
        name: "Maria Outra Firma",
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: f.firm_b.id,
        title: "Cobrança da firma B",
        contact_id: other_client.id,
        case_number: "1234567-33.2019.8.26.0053",
    })
    .await?;

    for (query, expected) in [
        ("1000123-35", "Cobrança contratual"),
        ("10001233520248260100", "Cobrança contratual"),
        ("trabalhista", "Reclamação trabalhista"),
        ("maria", "Reclamação trabalhista"),
    ] {
        app.get(format!("/erp/juridico/processos?q={query}"))
            .acting_as(&f.admin_a)
            .await
            .assert_ok()
            .assert_inertia()
            .has_count("cases.data", 1)
            .equals("cases.data.0.title", expected);
    }

    app.get("/erp/juridico/processos?q=1234567")
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("cases.data", 0);

    Ok(())
}

#[laravel::test]
async fn index_filters_by_status_type_area_and_responsible(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Ativo judicial",
        practice_area: "direito-tributario",
        responsible_user_id: f.admin_a.id,
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Arquivado",
        status: "archived",
    })
    .await?;
    create!(LegalCase::factory().extrajudicial() {
        firm_id: f.firm_a.id,
        title: "Consultoria",
    })
    .await?;

    for (query, expected) in [
        ("status=archived", "Arquivado"),
        ("case_type=extrajudicial", "Consultoria"),
        ("practice_area=direito-tributario", "Ativo judicial"),
        (&*format!("responsible_user_id={}", f.admin_a.id), "Ativo judicial"),
    ] {
        app.get(format!("/erp/juridico/processos?{query}"))
            .acting_as(&f.admin_a)
            .await
            .assert_ok()
            .assert_inertia()
            .has_count("cases.data", 1)
            .equals("cases.data.0.title", expected);
    }

    app.get("/erp/juridico/processos?status=bogus")
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("cases.data", 3);

    Ok(())
}

#[laravel::test]
async fn viewing_cases_requires_the_view_permission(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let outsider = member_without_permissions(&f.firm_a).await?;
    let legal_case = create!(LegalCase::factory() { firm_id: f.firm_a.id }).await?;

    app.get("/erp/juridico/processos")
        .acting_as(&outsider)
        .await
        .assert_forbidden();
    app.get(format!("/erp/juridico/cases/{}", legal_case.id))
        .acting_as(&outsider)
        .await
        .assert_forbidden();

    app.get(format!("/erp/juridico/cases/{}", legal_case.id))
        .acting_as(&f.collaborator_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Cases/Show")
        .equals("can_manage", false);

    Ok(())
}

#[laravel::test]
async fn other_firms_cases_are_not_found(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let case_b = create!(LegalCase::factory() {
        firm_id: f.firm_b.id,
        title: "Processo Sigiloso B",
    })
    .await?;

    app.get(format!("/erp/juridico/cases/{}", case_b.id))
        .acting_as(&f.admin_a)
        .await
        .assert_not_found();
    app.get(format!("/erp/juridico/cases/{}/editar", case_b.id))
        .acting_as(&f.admin_a)
        .await
        .assert_not_found();
    app.put(format!("/erp/juridico/cases/{}", case_b.id))
        .acting_as(&f.admin_a)
        .form(judicial_form("Tentativa"))
        .await
        .assert_not_found();

    app.assert_database_has(
        "legal_cases",
        json!({ "id": case_b.id, "title": "Processo Sigiloso B" }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn dossier_shows_client_deadlines_tasks_and_timeline_of_the_case(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let client = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Cliente Dossiê",
    })
    .await?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        contact_id: client.id,
        responsible_user_id: f.admin_a.id,
        cause_value_cents: 150_000,
    })
    .await?;
    let other_case = create!(LegalCase::factory() { firm_id: f.firm_a.id }).await?;
    create!(Deadline::factory() {
        firm_id: f.firm_a.id,
        legal_case_id: legal_case.id,
        title: "Contestação",
    })
    .await?;
    create!(Deadline::factory() {
        firm_id: f.firm_a.id,
        legal_case_id: other_case.id,
        title: "Prazo de outro processo",
    })
    .await?;
    create!(Task::factory() {
        firm_id: f.firm_a.id,
        legal_case_id: legal_case.id,
        title: "Juntar procuração",
    })
    .await?;
    app::models::record_activity(
        Some(f.firm_a.id),
        Some(f.admin_a.id),
        "legal_case.created",
        Some("LegalCase"),
        Some(legal_case.id),
        json!({}),
    )
    .await?;

    app.get(format!("/erp/juridico/cases/{}", legal_case.id))
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Cases/Show")
        .equals("legal_case.id", legal_case.id)
        .equals("legal_case.cause_value_cents", 150_000)
        .equals("client.name", "Cliente Dossiê")
        .equals("responsible.name", f.admin_a.name.clone())
        .has_count("deadlines", 1)
        .equals("deadlines.0.title", "Contestação")
        .has_count("tasks", 1)
        .equals("tasks.0.title", "Juntar procuração")
        .has_count("activity", 1)
        .equals("activity.0.action", "legal_case.created")
        .equals("can_manage", true)
        .equals("legal_case.is_sealed", false);

    Ok(())
}

#[laravel::test]
async fn creating_a_judicial_case_normalizes_the_cnj_number_and_logs_activity(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let client = create!(Contact::factory() { firm_id: f.firm_a.id }).await?;

    app.get("/erp/juridico/processos/novo")
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Cases/Form");

    let form = with(
        judicial_form("Cobrança contra Ré"),
        "contact_id",
        &client.id.to_string(),
    );
    let form = with(form, "responsible_user_id", &f.admin_a.id.to_string());
    app.post("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .form(form)
        .await
        .assert_redirect();

    let legal_case = LegalCase::query()
        .filter(LegalCase::title.eq("Cobrança contra Ré"))
        .first()
        .await?
        .expect("created case");
    assert_eq!(legal_case.firm_id, f.firm_a.id);
    assert_eq!(legal_case.case_number.as_deref(), Some("1000123-35.2024.8.26.0100"));
    assert_eq!(legal_case.cause_value_cents, Some(123_456));
    assert_eq!(legal_case.case_type, "judicial");
    assert_eq!(legal_case.contact_id, Some(client.id));
    assert_eq!(legal_case.responsible_user_id, Some(f.admin_a.id));
    assert_eq!(legal_case.state.as_deref(), Some("SP"));
    assert!(!legal_case.is_sealed);

    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": f.firm_a.id,
            "user_id": f.admin_a.id,
            "action": "legal_case.created",
            "subject_type": "LegalCase",
            "subject_id": legal_case.id,
        }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn invalid_cnj_check_digits_are_rejected_in_pt_br(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;

    app.post("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .form(with(
            judicial_form("Dígito errado"),
            "case_number",
            "1000123-36.2024.8.26.0100",
        ))
        .await
        .assert_invalid_messages(&[("case_number", "dígito verificador")]);

    app.post("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .form(with(judicial_form("Formato errado"), "case_number", "123-45"))
        .await
        .assert_invalid_messages(&[("case_number", "NNNNNNN-DD.AAAA.J.TR.OOOO")]);

    app.assert_database_count("legal_cases", 0).await;

    Ok(())
}

#[laravel::test]
async fn a_judicial_case_may_be_registered_before_filing(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;

    app.post("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .form(with(judicial_form("Pré-ajuizamento"), "case_number", ""))
        .await
        .assert_redirect();

    app.assert_database_has(
        "legal_cases",
        json!({ "title": "Pré-ajuizamento", "case_number": null }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn store_validates_required_fields_and_choices(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;

    app.post("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .form([
            ("case_type", "other"),
            ("title", ""),
            ("status", "deleted"),
            ("state", "XX"),
            ("practice_area", "astrologia"),
            ("cause_value", "1234.56"),
            ("opened_on", "2024-03-15"),
            ("closed_on", "2024-03-01"),
        ])
        .await
        .assert_invalid_messages(&[
            ("case_type", "Escolha"),
            ("title", "Informe o título"),
            ("status", "Escolha"),
            ("state", "Escolha"),
            ("practice_area", "Escolha"),
            ("cause_value", "valor"),
            ("closed_on", "encerramento"),
        ]);

    Ok(())
}

#[laravel::test]
async fn extrajudicial_cases_require_a_subject_and_drop_court_fields(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;

    app.post("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .form([
            ("case_type", "extrajudicial"),
            ("title", "Negociação"),
            ("status", "active"),
        ])
        .await
        .assert_invalid_messages(&[("subject", "Informe o assunto")]);

    let form = with(judicial_form("Negociação de contrato"), "case_type", "extrajudicial");
    let form = with(form, "subject", "Negociação contratual");
    app.post("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .form(form)
        .await
        .assert_redirect();

    let legal_case = LegalCase::query()
        .filter(LegalCase::title.eq("Negociação de contrato"))
        .first()
        .await?
        .expect("created case");
    assert_eq!(legal_case.case_type, "extrajudicial");
    assert_eq!(legal_case.subject.as_deref(), Some("Negociação contratual"));
    assert_eq!(legal_case.case_number, None);
    assert_eq!(legal_case.court, None);
    assert_eq!(legal_case.court_unit, None);
    assert_eq!(legal_case.instance, None);
    assert_eq!(legal_case.opposing_party.as_deref(), Some("Empresa Ré Ltda."));

    Ok(())
}

#[laravel::test]
async fn a_collaborator_without_manage_permission_cannot_create_or_update(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Original",
    })
    .await?;

    app.get("/erp/juridico/processos/novo")
        .acting_as(&f.collaborator_a)
        .await
        .assert_forbidden();
    app.post("/erp/juridico/processos")
        .acting_as(&f.collaborator_a)
        .form(judicial_form("Não autorizado"))
        .await
        .assert_forbidden();
    app.get(format!("/erp/juridico/cases/{}/editar", legal_case.id))
        .acting_as(&f.collaborator_a)
        .await
        .assert_forbidden();
    app.put(format!("/erp/juridico/cases/{}", legal_case.id))
        .acting_as(&f.collaborator_a)
        .form(judicial_form("Alterado"))
        .await
        .assert_forbidden();

    app.assert_database_missing("legal_cases", json!({ "title": "Não autorizado" }))
        .await;
    app.assert_database_has("legal_cases", json!({ "id": legal_case.id, "title": "Original" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn client_and_responsible_must_belong_to_the_firm(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let foreign_client = create!(Contact::factory() { firm_id: f.firm_b.id }).await?;
    let inactive = User::factory().create().await?;
    create!(FirmUser {
        firm_id: f.firm_a.id,
        user_id: inactive.id,
        profile_id: profile("AutonomousLawyer").await?.id,
        active: false,
    })
    .await?;

    let form = with(
        judicial_form("Cliente alheio"),
        "contact_id",
        &foreign_client.id.to_string(),
    );
    let form = with(form, "responsible_user_id", &f.admin_b.id.to_string());
    app.post("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .form(form)
        .await
        .assert_invalid_messages(&[("contact_id", "cliente"), ("responsible_user_id", "responsável")]);

    app.post("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .form(with(
            judicial_form("Membro inativo"),
            "responsible_user_id",
            &inactive.id.to_string(),
        ))
        .await
        .assert_invalid(&["responsible_user_id"]);

    app.assert_database_count("legal_cases", 0).await;

    Ok(())
}

#[laravel::test]
async fn updating_a_case_logs_changes_and_status_transitions(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Antes",
    })
    .await?;

    app.get(format!("/erp/juridico/cases/{}/editar", legal_case.id))
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Cases/Form")
        .equals("legal_case.id", legal_case.id);

    let form = with(judicial_form("Depois"), "status", "archived");
    app.put(format!("/erp/juridico/cases/{}", legal_case.id))
        .acting_as(&f.admin_a)
        .form(form)
        .await
        .assert_redirect();

    let updated = LegalCase::find_or_fail(legal_case.id).await?;
    assert_eq!(updated.title, "Depois");
    assert_eq!(updated.status, "archived");
    assert_eq!(updated.case_number.as_deref(), Some("1000123-35.2024.8.26.0100"));
    assert!(
        updated.closed_on.is_none(),
        "archiving without a date leaves closed_on empty"
    );

    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": f.firm_a.id,
            "action": "legal_case.updated",
            "subject_id": legal_case.id,
        }),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": f.firm_a.id,
            "action": "legal_case.status_changed",
            "subject_id": legal_case.id,
        }),
    )
    .await;

    let status_log = ActivityLog::query()
        .filter(ActivityLog::action.eq("legal_case.status_changed") & ActivityLog::subject_id.eq(legal_case.id))
        .first()
        .await?
        .expect("status log");
    assert_eq!(status_log.metadata, json!({ "from": "active", "to": "archived" }));

    let update_log = ActivityLog::query()
        .filter(ActivityLog::action.eq("legal_case.updated") & ActivityLog::subject_id.eq(legal_case.id))
        .first()
        .await?
        .expect("update log");
    assert!(
        !update_log.metadata.to_string().contains("Depois"),
        "activity metadata lists changed fields, never values"
    );

    Ok(())
}

#[laravel::test]
async fn editing_keeps_a_deactivated_responsible_but_rejects_assigning_one(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let former = User::factory().create().await?;
    create!(FirmUser {
        firm_id: f.firm_a.id,
        user_id: former.id,
        profile_id: profile("AutonomousLawyer").await?.id,
        active: false,
    })
    .await?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Caso antigo",
        responsible_user_id: former.id,
    })
    .await?;
    let other_case = create!(LegalCase::factory() { firm_id: f.firm_a.id }).await?;

    app.get(format!("/erp/juridico/cases/{}/editar", legal_case.id))
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .satisfies("members", |members: Vec<serde_json::Value>| {
            members
                .iter()
                .any(|m| m["name"].as_str().is_some_and(|n| n.ends_with("(inativo)")))
        });

    let form = with(
        judicial_form("Caso antigo renomeado"),
        "responsible_user_id",
        &former.id.to_string(),
    );
    app.put(format!("/erp/juridico/cases/{}", legal_case.id))
        .acting_as(&f.admin_a)
        .form(form.clone())
        .await
        .assert_redirect();
    let updated = LegalCase::find_or_fail(legal_case.id).await?;
    assert_eq!(updated.responsible_user_id, Some(former.id));
    assert_eq!(updated.title, "Caso antigo renomeado");

    app.put(format!("/erp/juridico/cases/{}", other_case.id))
        .acting_as(&f.admin_a)
        .form(form)
        .await
        .assert_invalid(&["responsible_user_id"]);

    Ok(())
}

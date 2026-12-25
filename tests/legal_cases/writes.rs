use app::support::practice_areas::PRACTICE_AREAS;
use serde_json::Value;

use super::*;

#[laravel::test]
async fn creating_a_judicial_case_normalizes_the_cnj_number_and_logs_activity(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let client = create!(Contact::factory() { firm_id: f.firm_a.id }).await?;

    assert_new_case_form_renders(&app, &f).await;

    create_judicial_case(&app, &f, &client).await;

    assert_created_case_is_logged(&app, &f, &client).await?;

    Ok(())
}

#[laravel::test]
async fn invalid_cnj_check_digits_are_rejected_in_pt_br(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;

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
    let f = fixture().await?;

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
    let f = fixture().await?;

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
    let f = fixture().await?;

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
    let f = fixture().await?;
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
    let f = fixture().await?;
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
    let f = fixture().await?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Antes",
    })
    .await?;

    assert_edit_page_renders(&app, &f, &legal_case).await;

    archive_case_with_new_title(&app, &f, &legal_case).await?;

    assert_update_activity_logged(&app, &f, &legal_case).await;

    assert_update_logs_hold_fields_not_values(&legal_case).await?;

    Ok(())
}

#[laravel::test]
async fn editing_keeps_a_deactivated_responsible_but_rejects_assigning_one(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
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

    assert_deactivated_member_listed(&app, &f, &legal_case).await;

    let form = save_deactivated_responsible(&app, &f, &legal_case, &former).await?;

    assert_assigning_deactivated_is_rejected(&app, &f, &other_case, form).await;

    Ok(())
}

async fn assert_new_case_form_renders(app: &Application, f: &Fixture) {
    app.get("/erp/juridico/processos/novo")
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Cases/Form");
}

async fn create_judicial_case(app: &Application, f: &Fixture, client: &Contact) {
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
}

async fn assert_created_case_is_logged(app: &Application, f: &Fixture, client: &Contact) -> laravel::Result<()> {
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

async fn assert_edit_page_renders(app: &Application, f: &Fixture, legal_case: &LegalCase) {
    app.get(format!("/erp/juridico/cases/{}/editar", legal_case.id))
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Cases/Form")
        .equals("legal_case.id", legal_case.id);
}

async fn archive_case_with_new_title(app: &Application, f: &Fixture, legal_case: &LegalCase) -> laravel::Result<()> {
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
    assert_eq!(
        updated.closed_on,
        Some(today()?),
        "archiving fills in today's date (#519)"
    );
    Ok(())
}

async fn assert_update_activity_logged(app: &Application, f: &Fixture, legal_case: &LegalCase) {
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
}

async fn assert_update_logs_hold_fields_not_values(legal_case: &LegalCase) -> laravel::Result<()> {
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

async fn assert_deactivated_member_listed(app: &Application, f: &Fixture, legal_case: &LegalCase) {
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
}

async fn save_deactivated_responsible(
    app: &Application,
    f: &Fixture,
    legal_case: &LegalCase,
    former: &User,
) -> laravel::Result<Vec<(&'static str, String)>> {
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
    Ok(form)
}

async fn assert_assigning_deactivated_is_rejected(
    app: &Application,
    f: &Fixture,
    other_case: &LegalCase,
    form: Vec<(&'static str, String)>,
) {
    app.put(format!("/erp/juridico/cases/{}", other_case.id))
        .acting_as(&f.admin_a)
        .form(form)
        .await
        .assert_invalid(&["responsible_user_id"]);
}

/// Every area of the list can be chosen, in the order of the titles, also the ones that came with #498.
#[laravel::test]
async fn a_case_may_have_every_practice_area(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let slugs: Vec<_> = PRACTICE_AREAS.iter().map(|(slug, _)| *slug).collect();
    app.get("/erp/juridico/processos/novo")
        .acting_as(&f.admin_a)
        .await
        .assert_inertia()
        .satisfies("practice_areas", |options: Vec<Value>| {
            options
                .iter()
                .filter_map(|option| option["value"].as_str())
                .eq(slugs.iter().copied())
        });
    for (slug, title) in PRACTICE_AREAS {
        let form = with(judicial_form(title), "case_number", "");
        app.post("/erp/juridico/processos")
            .acting_as(&f.admin_a)
            .form(with(form, "practice_area", slug))
            .await
            .assert_redirect();
        app.assert_database_has("legal_cases", json!({ "title": title, "practice_area": slug }))
            .await;
    }
    Ok(())
}

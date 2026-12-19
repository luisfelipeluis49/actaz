use super::*;

// --- Hearings ----------------------------------------------------------------------------------------------------

#[laravel::test]
async fn hearings_are_created_in_utc_updated_and_deleted_with_activity(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;

    let hearing = create_hearing_via_form(&app, &fx).await?;

    update_hearing_to_held(&app, &fx, &hearing).await;

    assert_hearing_updated(&app, &fx, &hearing).await?;

    assert_hearing_deleted(&app, &fx, &hearing).await?;

    Ok(())
}

#[laravel::test]
async fn hearing_validation_messages_are_in_portuguese(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;

    assert_required_fields_are_reported(&app, &fx).await;

    assert_conditional_fields_are_checked(&app, &fx).await;

    app.assert_database_count("hearings", 0).await;

    Ok(())
}

// --- Expert examinations -----------------------------------------------------------------------------------------

#[laravel::test]
async fn expert_examinations_store_fees_in_cents_and_log_status_changes(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;

    let examination = create_examination_and_check_fields(&app, &fx).await?;

    update_examination_to_report_filed(&app, &fx, &examination).await?;

    assert_examination_deleted(&app, &fx, &examination).await?;

    Ok(())
}

#[laravel::test]
async fn expert_examination_validation_messages_are_in_portuguese(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;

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
    let fx = seed().await?;

    assert_blank_examination_is_accepted(&app, &fx).await?;

    assert_blank_hearing_is_accepted(&app, &fx).await?;

    Ok(())
}

async fn create_hearing_via_form(app: &Application, fx: &Fixture) -> laravel::Result<Hearing> {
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
    Ok(hearing)
}

async fn update_hearing_to_held(app: &Application, fx: &Fixture, hearing: &Hearing) {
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
}

async fn assert_hearing_updated(app: &Application, fx: &Fixture, hearing: &Hearing) -> laravel::Result<()> {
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
    Ok(())
}

async fn assert_hearing_deleted(app: &Application, fx: &Fixture, hearing: &Hearing) -> laravel::Result<()> {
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

async fn assert_required_fields_are_reported(app: &Application, fx: &Fixture) {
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
}

async fn assert_conditional_fields_are_checked(app: &Application, fx: &Fixture) {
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
}

async fn create_examination_and_check_fields(app: &Application, fx: &Fixture) -> laravel::Result<ExpertExamination> {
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
    Ok(examination)
}

async fn update_examination_to_report_filed(
    app: &Application,
    fx: &Fixture,
    examination: &ExpertExamination,
) -> laravel::Result<()> {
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
    Ok(())
}

async fn assert_examination_deleted(
    app: &Application,
    fx: &Fixture,
    examination: &ExpertExamination,
) -> laravel::Result<()> {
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

async fn assert_blank_examination_is_accepted(app: &Application, fx: &Fixture) -> laravel::Result<()> {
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
    Ok(())
}

async fn assert_blank_hearing_is_accepted(app: &Application, fx: &Fixture) -> laravel::Result<()> {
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

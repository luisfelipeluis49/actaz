use laravel::testing::TestResponse;

use super::*;

/// The edit form as the page sends it: the five fields of the text empty, the rest as it is.
async fn blank_form(app: &Application, office: &Office, case: &LegalCase) -> Vec<(&'static str, String)> {
    let page = app
        .get(format!("{}/editar", case_path(case)))
        .acting_as(&office.admin)
        .await;
    let page = page.assert_ok().assert_inertia();
    page.equals("legal_case.title", "")
        .equals("legal_case.has_unreadable_text", true);
    let seen = page.prop("legal_case.updated_at").and_then(Value::as_str);
    vec![
        ("case_type", "judicial".into()),
        ("title", String::new()),
        ("status", "active".into()),
        ("case_number", String::new()),
        ("opposing_party", String::new()),
        ("description", String::new()),
        ("is_sealed", "1".into()),
        ("keeps_unreadable_text", "1".into()),
        ("court_unit", "3ª Vara de Família".into()),
        ("updated_at", seen.expect("updated_at").into()),
    ]
}

fn with(mut form: Vec<(&'static str, String)>, changes: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    for (key, value) in changes {
        form.retain(|(name, _)| name != key);
        form.push((key, (*value).to_owned()));
    }
    form
}

async fn save(app: &Application, office: &Office, case: &LegalCase, form: Vec<(&'static str, String)>) -> TestResponse {
    app.put(case_path(case)).acting_as(&office.admin).form(form).await
}

#[laravel::test]
async fn saving_without_a_new_text_keeps_the_stored_bytes(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (case, lost) = unreadable_case(&office).await?;
    let before = stored_text(&case).await?;
    assert_eq!(before.0.as_deref(), Some(lost.as_str()));
    assert!(before.1.is_some());

    let form = blank_form(&app, &office, &case).await;
    save(&app, &office, &case, form)
        .await
        .assert_redirect_to(case_path(&case));

    let after = LegalCase::find_or_fail(case.id).await?;
    assert_eq!(
        after.court_unit.as_deref(),
        Some("3ª Vara de Família"),
        "the rest is saved"
    );
    assert_eq!(stored_text(&case).await?, before);
    assert!(after.is_sealed);
    Ok(())
}

#[laravel::test]
async fn an_extrajudicial_case_is_saved_without_its_subject(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (case, _) = unreadable_case(&office).await?;
    db::query!("UPDATE legal_cases SET case_type = 'extrajudicial', case_number_index = NULL WHERE id = {case.id}")
        .update()
        .await?;
    let before = stored_text(&case).await?;

    let form = with(
        blank_form(&app, &office, &case).await,
        &[("case_type", "extrajudicial"), ("subject", "")],
    );
    save(&app, &office, &case, form.clone())
        .await
        .assert_redirect_to(case_path(&case));
    assert_eq!(stored_text(&case).await?, before);

    let seen = LegalCase::find_or_fail(case.id).await?.updated_at.to_string();
    let typed = with(form, &[("title", "Consultoria"), ("updated_at", &seen)]);
    save(&app, &office, &case, typed).await.assert_invalid(&["subject"]);
    assert_eq!(stored_text(&case).await?, before);
    Ok(())
}

#[laravel::test]
async fn a_typed_text_replaces_the_lost_one(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (case, _) = unreadable_case(&office).await?;
    let before = stored_text(&case).await?;
    let form = blank_form(&app, &office, &case).await;

    // Without the number the index would go, and nobody would find the case by it.
    save(&app, &office, &case, with(form.clone(), &[("title", TITLE)]))
        .await
        .assert_invalid(&["case_number"]);
    save(&app, &office, &case, with(form.clone(), &[("case_number", NUMBER)]))
        .await
        .assert_invalid(&["title"]);
    save(
        &app,
        &office,
        &case,
        with(form.clone(), &[("title", PLACEHOLDER), ("case_number", NUMBER)]),
    )
    .await
    .assert_invalid(&["title"]);
    assert_eq!(stored_text(&case).await?, before);

    let whole = with(form, &[("title", "Guarda, digitada de novo"), ("case_number", NUMBER)]);
    save(&app, &office, &case, whole)
        .await
        .assert_redirect_to(case_path(&case));
    let after = LegalCase::find_or_fail(case.id).await?;
    assert_eq!(after.text().title, "Guarda, digitada de novo");
    assert_eq!(after.text().case_number.as_deref(), Some(NUMBER));
    let (stored, index) = stored_text(&case).await?;
    assert_ne!(stored, before.0);
    assert_eq!(index, before.1);
    assert!(!stored.expect("ciphertext").contains("Guarda"));
    Ok(())
}

/// The page shows the subject of a judicial case only now, so that nothing of the lost text has to be left out.
#[laravel::test]
async fn all_five_fields_of_a_judicial_case_can_be_typed(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (case, _) = unreadable_case(&office).await?;
    let typed = [
        ("title", "Guarda"),
        ("case_number", NUMBER),
        ("subject", "Regulamentação de visitas"),
        ("opposing_party", "Pessoa Contrária"),
        ("description", "Relato completo"),
    ];
    let form = with(blank_form(&app, &office, &case).await, &typed);
    save(&app, &office, &case, form)
        .await
        .assert_redirect_to(case_path(&case));
    let text = LegalCase::find_or_fail(case.id).await?.real_text().expect("readable");
    let stored = [
        Some(text.title),
        text.case_number,
        text.subject,
        text.opposing_party,
        text.description,
    ];
    assert_eq!(stored, typed.map(|(_, value)| Some(value.to_owned())));
    Ok(())
}

/// The hidden field of the page lets nothing empty into a case that can be read, or into a new one.
#[laravel::test]
async fn the_field_of_the_page_does_not_excuse_an_empty_title(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let case = create!(LegalCase::factory() { firm_id: office.firm.id, title: "Cobrança" }).await?;
    let form = [
        ("case_type", "judicial"),
        ("title", ""),
        ("status", "active"),
        ("keeps_unreadable_text", "1"),
    ];
    let seen = case.updated_at.to_string();
    let edit = form.into_iter().chain([("updated_at", seen.as_str())]);
    app.put(case_path(&case))
        .acting_as(&office.admin)
        .form(edit.collect::<Vec<_>>())
        .await
        .assert_invalid(&["title"]);
    app.post("/erp/juridico/processos")
        .acting_as(&office.admin)
        .form(form)
        .await
        .assert_invalid(&["title"]);
    assert_eq!(LegalCase::find_or_fail(case.id).await?.title, "Cobrança");
    Ok(())
}

/// The last line of defence, under every form and job.
#[laravel::test]
async fn the_model_refuses_the_placeholder(_: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (mut case, _) = unreadable_case(&office).await?;
    let before = stored_text(&case).await?;
    let shown = case.text();
    assert!(case.write_text(shown, true).await.is_err());
    assert_eq!(stored_text(&case).await?, before);
    let contact = create!(Contact::factory() {
        firm_id: office.firm.id,
        subject: Some(PLACEHOLDER.to_owned()),
    })
    .await;
    assert!(contact.is_err());
    Ok(())
}

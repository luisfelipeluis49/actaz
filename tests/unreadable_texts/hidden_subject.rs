//! The form of a judicial case has no field for the subject, so a save leaves the stored one as it is (#519).

use super::*;

/// What the form of a judicial case sends.
fn judicial_form(title: &str) -> Vec<(&'static str, String)> {
    vec![
        ("case_type", "judicial".into()),
        ("title", title.into()),
        ("status", "active".into()),
        ("case_number", NUMBER.into()),
        ("opposing_party", String::new()),
        ("description", "Outra descrição".into()),
    ]
}

async fn case_with_subject(office: &Office, case_type: &str) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: office.firm.id,
        case_type: case_type,
        title: TITLE,
        case_number: (case_type == "judicial").then(|| NUMBER.to_owned()),
        subject: Some("Guarda e alimentos".to_owned()),
    })
    .await
}

async fn subject_after(
    app: &Application,
    office: &Office,
    case: &LegalCase,
    form: Vec<(&'static str, String)>,
) -> laravel::Result<Option<String>> {
    app.put(case_path(case))
        .acting_as(&office.admin)
        .form(form)
        .await
        .assert_redirect_to(case_path(case));
    let after = LegalCase::find_or_fail(case.id).await?;
    let text = after.real_text().expect("a readable text");
    assert_eq!(
        text.description.as_deref(),
        Some("Outra descrição"),
        "the form is saved"
    );
    Ok(text.subject)
}

#[laravel::test]
async fn a_judicial_case_keeps_its_subject(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let mut case = case_with_subject(&office, "judicial").await?;
    let kept = Some("Guarda e alimentos".to_owned());
    assert_eq!(subject_after(&app, &office, &case, judicial_form(TITLE)).await?, kept);

    case = LegalCase::find_or_fail(case.id).await?;
    case.seal(office.admin.id).await?;
    let mut sealed = judicial_form("Outro título");
    sealed.push(("is_sealed", "1".into()));
    assert_eq!(subject_after(&app, &office, &case, sealed).await?, kept);
    Ok(())
}

/// The form drops the field with the change of the type; the subject is still in the case when it changes back.
#[laravel::test]
async fn a_case_that_becomes_judicial_keeps_its_subject(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let case = case_with_subject(&office, "extrajudicial").await?;
    let kept = subject_after(&app, &office, &case, judicial_form(TITLE)).await?;
    assert_eq!(kept.as_deref(), Some("Guarda e alimentos"));
    Ok(())
}

/// The subject that somebody types for a judicial case with an unreadable text outlives the next save.
#[laravel::test]
async fn a_subject_typed_again_outlives_the_next_save(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (case, _) = unreadable_case(&office).await?;
    let mut form = judicial_form(TITLE);
    form.extend([("subject", "Assunto de novo".to_owned()), ("is_sealed", "1".to_owned())]);
    let typed = subject_after(&app, &office, &case, form).await?;
    assert_eq!(typed.as_deref(), Some("Assunto de novo"));

    let mut next = judicial_form("Título mudado");
    next.push(("is_sealed", "1".into()));
    let case = LegalCase::find_or_fail(case.id).await?;
    let kept = subject_after(&app, &office, &case, next).await?;
    assert_eq!(kept.as_deref(), Some("Assunto de novo"));
    Ok(())
}

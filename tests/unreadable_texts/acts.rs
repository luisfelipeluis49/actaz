//! Where the value itself is needed, nobody gets the words of the page instead of it.

use app::models::case_court::court_for;
use app::models::legal_case::UNREADABLE_CASE;
use app::services::agent_runtime::case_context::{CaseAccess, resolve_case};
use app::services::court_filing::{CreatePackageInput, create_package};
use app::services::process_monitoring;
use laravel::model::update;
use laravel::validation::InvalidInput;

use super::*;
use crate::common::finance::{category, member_id};

#[laravel::test]
async fn the_secrecy_of_an_unreadable_case_is_not_released(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (mut case, _) = unreadable_case(&office).await?;
    db::query!(
        "UPDATE legal_cases SET secrecy_lifted_on = '2027-03-01', secrecy_lifted_by_user_id = {office.lawyer.id}
         WHERE id = {case.id}"
    )
    .update()
    .await?;
    let before = stored_text(&case).await?;
    app.post(format!("{}/liberacao", case_path(&case)))
        .acting_as(&office.admin)
        .form([("confirm", "1")])
        .await
        .assert_invalid(&["confirm"]);
    assert!(case.unseal().await.is_err(), "also under the page");
    assert_eq!(stored_text(&case).await?, before);
    assert!(LegalCase::find_or_fail(case.id).await?.is_sealed);
    Ok(())
}

/// The number tells the court and the court tells the holidays: without it the fatal date would be another one. The
/// court written on the case is not encrypted, so it still counts.
#[laravel::test]
async fn a_deadline_needs_the_court_from_the_person(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (mut case, _) = unreadable_case(&office).await?;
    update!(case { court: None::<String> }).await?;
    assert!(court_for(None, &case).await.is_err());
    assert_eq!(court_for(Some("8.26"), &case).await?.code().as_deref(), Some("8.26"));

    let path = format!(
        "/erp/juridico/prazos/calculo?legal_case_id={}&kind=procedural&trigger_kind=intimation\
         &trigger_date=2027-03-01&length=15&unit=business_days",
        case.id
    );
    let refused = app.get(&path).acting_as(&office.admin).await;
    refused.assert_ok().assert_json_path("ready", true);
    let message = refused.json()["error"].to_string();
    assert!(message.contains("Informe o tribunal"), "{message}");
    // Only that fault is said in words. A place that the court does not have is an error of the form, as in any case.
    app.get(format!("{path}&case_place=nenhuma"))
        .acting_as(&office.admin)
        .await
        .assert_invalid(&["case_place"]);
    app.get(format!("{path}&court_ref=8.26"))
        .acting_as(&office.admin)
        .await
        .assert_ok()
        .assert_json_path("court_ref", "8.26");

    update!(case {
        court: Some("TJSP".to_owned())
    })
    .await?;
    assert_eq!(court_for(None, &case).await?.code().as_deref(), Some("8.26"));
    Ok(())
}

fn package(cnj_number: Option<&str>) -> CreatePackageInput {
    CreatePackageInput {
        title: "Manifestação".to_owned(),
        cnj_number: cnj_number.map(str::to_owned),
        petition_kind: "manifestacao".to_owned(),
        deadline_id: None,
        classe_processual: None,
        assunto_processual: None,
        notes: None,
        double_check_required: false,
    }
}

/// The client agreed that the sealed case is monitored.
async fn opt_in(case: &LegalCase) -> laravel::Result<LegalCase> {
    let reason = laravel::crypt::encrypt_string("Autorizado pelo cliente")?;
    db::query!(
        "UPDATE legal_cases SET sealed_monitoring_opted_in = true, sealed_monitoring_opted_in_at = now(),
             sealed_monitoring_reason_encrypted = {reason}
         WHERE id = {case.id}"
    )
    .update()
    .await?;
    LegalCase::find_or_fail(case.id).await
}

/// How many monitors the case has.
async fn monitors(case: &LegalCase) -> laravel::Result<Option<i64>> {
    db::query!("SELECT count(*) FROM process_monitors WHERE legal_case_id = {case.id}")
        .scalar::<i64>()
        .await
}

#[laravel::test]
async fn a_filing_without_a_number_is_refused(_: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (case, _) = unreadable_case(&office).await?;
    let refused = create_package(&case, &office.admin, package(None)).await;
    let refused = refused.expect_err("no number");
    let invalid = refused.downcast_ref::<InvalidInput>().expect("a field error");
    assert_eq!(
        invalid.errors()["cnj_number"],
        ["Não foi possível ler o número deste processo. Digite o número ou fale com o suporte."]
    );
    create_package(&case, &office.admin, package(Some(NUMBER))).await?;
    Ok(())
}

/// A case like it that can be read is monitored, so only the text is the reason.
#[laravel::test]
async fn the_monitoring_is_refused_for_the_text_alone(_: Application) -> laravel::Result<()> {
    let office = office().await?;
    let mut readable = create!(LegalCase::factory() {
        firm_id: office.firm.id,
        title: "Cobrança",
        case_number: Some("0001234-32.2023.5.02.0001".to_owned()),
    })
    .await?;
    readable.seal(office.admin.id).await?;
    let readable = opt_in(&readable).await?;
    process_monitoring::enable(office.firm.id, office.admin.id, &readable, "fake").await?;
    assert_eq!(monitors(&readable).await?, Some(1));

    let (case, _) = unreadable_case(&office).await?;
    let case = opt_in(&case).await?;
    let refused = process_monitoring::enable(office.firm.id, office.admin.id, &case, "fake").await;
    let refused = refused.expect_err("no number");
    let invalid = refused.downcast_ref::<InvalidInput>().expect("a field error");
    assert_eq!(invalid.errors()["legal_case_id"], [UNREADABLE_CASE]);
    assert_eq!(monitors(&case).await?, Some(0));
    Ok(())
}

/// The assistant learns of a sealed case only that it is sealed, whatever its text.
#[laravel::test]
async fn the_ai_gets_neither_the_text_nor_the_words_about_it(_: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (case, _) = unreadable_case(&office).await?;
    let access = resolve_case(&office.admin, office.firm.id, case.id).await?;
    assert!(matches!(access, CaseAccess::Sealed { id } if id == case.id));
    Ok(())
}

/// The summary for the client: nothing instead of the words of the page, and the page tells the office why.
#[laravel::test]
async fn the_client_and_the_ai_get_no_unreadable_summary(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let client = create!(Contact::factory() { firm_id: office.firm.id }).await?;
    let case = create!(LegalCase::factory() {
        firm_id: office.firm.id,
        contact_id: Some(client.id),
        title: "Cobrança",
        portal_enabled: true,
    })
    .await?;
    let summary = lost()?;
    db::query!("UPDATE legal_cases SET portal_status_summary_encrypted = {summary} WHERE id = {case.id}")
        .update()
        .await?;
    let stored = LegalCase::find_or_fail(case.id).await?;
    assert_eq!(stored.summary_for_client(), None);
    assert!(!stored.has_unreadable_text(), "the case itself can be read");

    app.get(case_path(&case))
        .acting_as(&office.admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("portal_status_summary", Value::Null)
        .equals("portal_summary_unreadable", true);
    let save = |typed: &str| {
        app.put(format!("{}/portal", case_path(&case)))
            .acting_as(&office.admin)
            .json(json!({ "portal_enabled": true, "portal_status_summary": typed }))
    };
    save("").await.assert_redirect();
    save(PLACEHOLDER).await.assert_invalid(&["portal_status_summary"]);
    let kept = db::query!("SELECT portal_status_summary_encrypted FROM legal_cases WHERE id = {case.id}")
        .scalar::<String>()
        .await?;
    assert_eq!(kept, Some(summary));
    Ok(())
}

/// The file with the accounts goes to other people, such as the accountant.
#[laravel::test]
async fn the_file_of_the_accounts_has_no_words_of_the_page(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (case, _) = unreadable_case(&office).await?;
    let category = category(office.firm.id, "honorarios_contratuais").await?;
    let description = laravel::crypt::encrypt_string("Honorários")?;
    let member = member_id(office.firm.id, office.admin.id).await?;
    db::query!(
        "WITH title AS (
             INSERT INTO finance_titles (firm_id, kind, category_id, description, issued_on, due_on,
                                         competence_month, amount_cents, created_by)
             VALUES ({office.firm.id}, 'receber', {category}, {description}, '2027-03-01', '2027-03-10',
                     '2027-03-01', 1000, {member}) RETURNING id
         )
         INSERT INTO finance_title_links (firm_id, title_id, legal_case_id)
         SELECT {office.firm.id}, id, {case.id} FROM title"
    )
    .insert()
    .await?;
    let file = app
        .get("/erp/financeiro/titulos.csv?kind=receber")
        .acting_as(&office.admin)
        .await;
    file.assert_ok()
        .assert_see("Honorários")
        .assert_see("Não pôde ser lido")
        .assert_dont_see(PLACEHOLDER);
    Ok(())
}

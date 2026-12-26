//! Client money with a text that no key opens (#519): the page and the file keep every row, and the printed statement
//! for the client tells whom to ask.

use super::authorization::{create_with_agreement_and_titles, seed_fee_agreements};
use super::expenses::statement_for;
use super::rotation::seed_protected;
use super::*;
use crate::common::encrypted::{NOT_READABLE, PLACEHOLDER, assert_opens, lose, lost, stored};

const NEUTRAL: &str = "Texto indisponível no momento. Fale com o escritório.";

#[laravel::test]
async fn the_page_and_the_file_keep_the_receipts_and_the_statement(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let made = seed_protected(firm.id, &admin, member_id).await?;
    let details = lost()?;
    let contact = made.contact;
    query!("UPDATE client_fund_bank_details SET details_encrypted={details} WHERE contact_id={contact}")
        .update()
        .await?;
    lose("client_fund_receipts", "description_encrypted", made.second_receipt).await?;
    lose("fee_retention_authorizations", "clause_encrypted", made.authorization).await?;
    lose("client_fund_statements", "proof_reference_encrypted", made.statement).await?;

    assert_opens(&app, &admin, PATH, "Crédito de valores do cliente").await;
    let file = app.get(format!("{PATH}/prestacoes.csv")).acting_as(&admin).await;
    file.assert_ok();
    let text = file.text();
    assert!(text.contains(NOT_READABLE) && !text.contains(PLACEHOLDER), "{text}");
    app.get(PATH)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("bank_details", json!([[contact, null]]));
    Ok(())
}

#[laravel::test]
async fn the_printed_statement_never_has_the_words_of_the_office(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let made = seed_protected(firm.id, &admin, member_id).await?;
    lose("client_fund_statements", "proof_reference_encrypted", made.statement).await?;
    lose("client_fund_statements", "tax_description_encrypted", made.statement).await?;

    let in_office = format!("{PATH}/prestacoes/{}", made.statement);
    assert_opens(&app, &admin, &in_office, "Cliente com campos criptografados").await;
    let printed = app.get(format!("{in_office}/imprimir")).acting_as(&admin).await;
    printed.assert_ok();
    let text = printed.text();
    assert!(text.contains(NEUTRAL) && !text.contains(PLACEHOLDER), "{text}");
    Ok(())
}

/// A case without a number is named by its title, and the title of a sealed one can be lost.
#[laravel::test]
async fn the_printed_statement_has_no_lost_title_of_a_case(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente do inventário").await?;
    let mut case =
        create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact), case_number: None }).await?;
    case.seal(admin.id).await?;
    let holding = account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?;
    let office = account(firm.id, &admin, "banco", "Conta do escritório").await?;
    let day = "2027-05-10";
    let money = receipt(firm.id, &admin, member_id, contact, holding, Some(case.id), day, 10_000).await?;
    let made = statement_for(
        firm.id,
        &admin,
        member_id,
        (holding, office),
        &[money],
        &[],
        day,
        "TRF-9",
    )
    .await?;
    lose("legal_cases", "sealed_text", case.id).await?;

    let in_office = format!("{PATH}/prestacoes/{made}");
    assert_opens(&app, &admin, &in_office, PLACEHOLDER).await;
    let printed = app.get(format!("{in_office}/imprimir")).acting_as(&admin).await;
    printed.assert_ok();
    let text = printed.text();
    assert!(text.contains(NEUTRAL) && !text.contains(PLACEHOLDER), "{text}");
    Ok(())
}

/// The clause is what lets the firm keep its fee. Nobody can check one that no key opens, so the money stays.
#[laravel::test]
async fn a_lost_clause_keeps_no_money_of_the_client(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let contact = client(firm.id, "Cliente com cláusula perdida").await?;
    let legal_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact) }).await?;
    let c = Ctx {
        firm_id: firm.id,
        admin: &admin,
        member_id,
        contact,
        holding: account(firm.id, &admin, "transitoria_terceiros", "Custódia").await?,
        office: account(firm.id, &admin, "banco", "Conta do escritório").await?,
        destination: account(firm.id, &admin, "banco", "Conta do cliente").await?,
    };
    let agreement = seed_fee_agreements(&c, legal_case.id).await?;
    let receipt = c.fund(Some(legal_case.id), "2027-05-11", 10_000).await?;
    let kept = lose("case_fee_agreements", "retention_clause_encrypted", agreement).await?;

    let refused = create_with_agreement_and_titles(&c, agreement, &[receipt], "2027-05-18", "TRF-1").await;

    let refused = format!("{:?}", refused.expect_err("no money is kept"));
    assert!(refused.contains("Não foi possível ler a cláusula"), "{refused}");
    let statements = query!("SELECT count(*) FROM client_fund_statements WHERE firm_id={firm.id}");
    assert_eq!(statements.scalar::<i64>().await?, Some(0));
    let after = stored("case_fee_agreements", "retention_clause_encrypted", agreement).await?;
    assert_eq!(after, Some(kept));
    Ok(())
}

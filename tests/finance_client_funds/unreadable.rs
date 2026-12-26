//! Client money with a text that no key opens (#519): the page and the file keep every row, and the printed statement
//! for the client tells whom to ask.

use super::rotation::seed_protected;
use super::*;
use crate::common::encrypted::{NOT_READABLE, PLACEHOLDER, assert_opens, lose, lost};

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

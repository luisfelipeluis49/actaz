//! One movement, title or account whose text no key opens (#519): the lists and the files keep every amount, and a
//! client never pays into something that cannot be read.

use super::*;
use crate::common::encrypted::{NOT_READABLE, PLACEHOLDER, assert_opens, lose, stored};
use serde_json::{Value, json};

async fn entry(firm_id: i64, admin: &User, account_id: i64, description: &str) -> laravel::Result<i64> {
    let input = finance::NewEntry {
        account_id,
        category_id: category_id(firm_id, "honorarios_contratuais").await?,
        amount_cents: 10_000,
        direction: "entrada",
        occurred_on: "2027-04-02",
        competence_month: "2027-04-01",
        description,
        contact_id: None,
        legal_case_id: None,
        created_by: member_id(firm_id, admin.id).await?,
        audit_user_id: admin.id,
    };
    finance::create_entry(firm_id, input).await
}

async fn title(firm_id: i64, admin: &User, description: &str) -> laravel::Result<i64> {
    let input = finance::NewTitle {
        kind: "pagar",
        category_id: category_id(firm_id, "aluguel").await?,
        default_account_id: None,
        contact_id: None,
        legal_case_id: None,
        description,
        document_number: None,
        issued_on: "2027-04-01",
        due_on: "2027-04-20",
        competence_month: "2027-04-01",
        amount_cents: 20_000,
        installments: 1,
        created_by: member_id(firm_id, admin.id).await?,
        audit_user_id: admin.id,
    };
    Ok(finance::create_titles(firm_id, input).await?[0])
}

async fn csv(app: &Application, admin: &User, path: &str, healthy: &str) {
    let file = app.get(path).acting_as(admin).await;
    file.assert_ok();
    let text = file.text();
    assert!(text.contains(healthy) && text.contains(NOT_READABLE), "{path}: {text}");
    assert!(!text.contains(PLACEHOLDER), "{path} is no page");
}

#[laravel::test]
async fn the_movements_and_the_book_keep_the_one_that_is_lost(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup_on(&app, "2027-04-30").await?;
    let bank = account(firm.id, "Conta", 0).await?;
    entry(firm.id, &admin, bank, "Entrada legível").await?;
    let damaged = entry(firm.id, &admin, bank, "Entrada perdida").await?;
    lose("finance_entries", "description", damaged).await?;

    let list = format!("{PATH}?account_id={bank}&from=2027-04&until=2027-04");
    assert_opens(&app, &admin, &list, "Entrada legível").await;
    let book = "/erp/financeiro/livro-caixa?from=2027-04&until=2027-04";
    let page = app.get(book).acting_as(&admin).await;
    page.assert_ok();
    assert!(
        page.text().contains("20000"),
        "the lost entry of 100 reais still counts"
    );
    Ok(())
}

#[laravel::test]
async fn the_titles_and_the_cash_flow_keep_the_one_that_is_lost(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup_on(&app, "2027-04-10").await?;
    title(firm.id, &admin, "Aluguel legível").await?;
    let damaged = title(firm.id, &admin, "Aluguel perdido").await?;
    lose("finance_titles", "description", damaged).await?;

    assert_opens(&app, &admin, "/erp/financeiro/titulos?kind=pagar", "Aluguel legível").await;
    csv(
        &app,
        &admin,
        "/erp/financeiro/titulos.csv?kind=pagar",
        "Aluguel legível",
    )
    .await;
    for flow in ["/erp/financeiro/fluxo-de-caixa", "/erp/financeiro/fluxo-de-caixa.csv"] {
        let flow = app.get(flow).acting_as(&admin).await;
        flow.assert_ok();
        assert!(flow.text().contains("40000"), "both of the 200 reais count");
    }
    Ok(())
}

async fn bank_with_details(app: &Application, admin: &User, firm_id: i64) -> laravel::Result<i64> {
    let bank = account(firm_id, "Conta dos clientes", 0).await?;
    put_details(app, admin, bank, "998877", "529.982.247-25").await;
    Ok(bank)
}

async fn put_details(app: &Application, admin: &User, bank: i64, number: &str, pix: &str) {
    let data = json!({
        "bank_code": "001", "branch": "1234-5", "account_number": number, "pix_key": pix, "shown_on_invoices": true
    });
    app.put(format!("{PATH}/contas/{bank}/recebimento"))
        .acting_as(admin)
        .json(data)
        .await
        .assert_redirect();
}

/// The invoice shows the number, and not a key that nobody can read. A save without a new key keeps the stored one.
#[laravel::test]
async fn an_unreadable_pix_key_is_not_payable_and_a_blank_save_keeps_it(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup().await?;
    let bank = bank_with_details(&app, &admin, firm.id).await?;
    let kept = lose("finance_accounts", "pix_key_encrypted", bank).await?;

    let receiving = finance::receiving_account(firm.id)
        .await?
        .expect("the number still works");
    assert_eq!(receiving.account_number.as_deref(), Some("998877"));
    assert_eq!(receiving.pix_key, None);
    app.get(PATH).acting_as(&admin).await.assert_ok();

    put_details(&app, &admin, bank, "", "").await;
    assert_eq!(
        stored("finance_accounts", "pix_key_encrypted", bank).await?.as_deref(),
        Some(kept.as_str())
    );
    put_details(&app, &admin, bank, "", "financeiro@exemplo.adv.br").await;
    let receiving = finance::receiving_account(firm.id).await?.expect("account");
    assert_eq!(receiving.pix_key.as_deref(), Some("financeiro@exemplo.adv.br"));
    Ok(())
}

#[laravel::test]
async fn a_client_is_told_no_account_when_nothing_of_it_can_be_read(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup().await?;
    let bank = bank_with_details(&app, &admin, firm.id).await?;
    lose("finance_accounts", "pix_key_encrypted", bank).await?;
    lose("finance_accounts", "account_number_encrypted", bank).await?;

    assert!(finance::receiving_account(firm.id).await?.is_none());
    let state = finance::receiving_state(firm.id).await?;
    assert_eq!(serde_json::to_value(state)?, Value::from("unreadable"));
    app.get(PATH).acting_as(&admin).await.assert_ok();
    Ok(())
}

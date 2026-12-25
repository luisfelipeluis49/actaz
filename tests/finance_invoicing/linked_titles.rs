//! The receivable of an invoice is cancelled with the invoice, whoever asks (#519): the page of titles says so.
use super::*;
use crate::common::finance::category;
use crate::common::members::member_with_permissions;

const TITLES: &str = "/erp/financeiro/titulos";

/// An issued invoice: its id, its receivable and its number.
async fn issued(firm_id: i64, admin_id: i64, client_id: i64, case_id: i64) -> laravel::Result<(i64, i64, String)> {
    let hour = approved_entry(firm_id, admin_id, case_id, 20_000).await?;
    let draft = invoicing::create_draft(firm_id, client_id, &[hour], "2027-02-01", false, None, None, admin_id).await?;
    let fees = category(firm_id, "honorarios_contratuais").await?;
    invoicing::emit(firm_id, draft, fees, "2099-03-31", "2027-03-01", admin_id).await?;
    let row = query!("SELECT id, receivable_title_id, invoice_number FROM invoices WHERE id={draft}");
    Ok(row.select_one_as().await?.expect("invoice"))
}

#[laravel::test]
async fn the_title_of_an_invoice_points_to_the_invoice(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let (invoice, title, number) = issued(firm.id, admin.id, client.id, case.id).await?;
    let address = format!("/erp/financeiro/faturamento?q={number}");
    let colleague = member_with_permissions(&firm, &["finance.view", "finance.manage", "law.cases.view"]).await?;
    for person in [&admin, &colleague] {
        let page = app
            .get(format!("{TITLES}?kind=receber"))
            .acting_as(person)
            .await
            .assert_ok()
            .assert_inertia();
        let linked = page.prop("linked_titles").unwrap().as_array().unwrap();
        let own = linked.iter().find(|row| row["title_id"] == title);
        let expected = json!({"title_id":title,"source":"fatura","href":address});
        assert_eq!(own, Some(&expected));
    }
    let found = app
        .get(&address)
        .acting_as(&colleague)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(found.prop("invoices.0.id").unwrap(), invoice);

    // Somebody who did not create it is refused too, and told the way.
    let answer = app
        .post(format!("{TITLES}/{title}/cancelamentos"))
        .acting_as(&colleague)
        .json(json!({"reason":"Emitida por engano"}))
        .await;
    answer.assert_invalid(&["reason"]);
    assert!(
        answer.json()["errors"]["reason"]
            .to_string()
            .contains("cancele pela fatura")
    );
    Ok(())
}

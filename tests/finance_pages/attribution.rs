//! What each case is billed for, and what waits to be billed, against the invoicing screens.

use super::*;
use app::services::case_billing;
use std::collections::BTreeMap;

/// An invoice over one hour of case C and one reimbursable expense of case B.
async fn invoice_with_expense(books: &Books) -> laravel::Result<()> {
    let firm = books.firm.id;
    let hour = approved_hour(books, books.case_c, 50_000).await?;
    let cost = expense(books, books.case_b, "2027-02-21", 3_000).await?;
    let draft = invoicing::create_draft_with_expenses(
        firm,
        books.client,
        &[hour],
        &[cost],
        "2027-03-01",
        false,
        None,
        None,
        books.admin.id,
    )
    .await?;
    let fees = category(firm, "honorarios_contratuais").await?;
    invoicing::emit(firm, draft, fees, "2099-03-31", "2027-03-01", books.admin.id).await?;
    Ok(())
}

/// The invoice's own reimbursement title belongs to the expense's case, not to "no case".
#[laravel::test]
async fn an_invoices_expense_title_counts_for_the_expenses_case(app: Application) -> laravel::Result<()> {
    let books = books().await?;
    let before = page(&app, &books.admin, BILLING).await?["listing"].clone();
    invoice_with_expense(&books).await?;
    let after = page(&app, &books.admin, BILLING).await?["listing"].clone();

    let invoiced = |listing: &Value, case_id: i64| {
        let rows = listing["rows"].as_array().expect("rows");
        cents(&rows.iter().find(|row| row["case_id"] == case_id).expect("row")["figures"]["invoiced_cents"])
    };
    assert_eq!(invoiced(&after, books.case_b) - invoiced(&before, books.case_b), 3_000);
    // R$ 500,00 of fees: IRRF (R$ 7,50) and CSLL (R$ 5,00) are under the minimum.
    assert_eq!(invoiced(&after, books.case_c) - invoiced(&before, books.case_c), 50_000);
    assert_eq!(after["unassigned"], before["unassigned"]);
    Ok(())
}

/// Emitting links the expenses to the invoice's reimbursement title, so the invoice items behind it must not
/// count a second time: that left single shares wrong, with negative open amounts, though the sums agreed.
#[laravel::test]
async fn an_invoices_expense_title_is_split_once(_app: Application) -> laravel::Result<()> {
    let books = books().await?;
    invoice_with_expense(&books).await?;
    let firm = books.firm.id;
    let title = query!("SELECT expense_receivable_title_id FROM invoices WHERE firm_id={firm} AND expense_cents>0")
        .scalar::<i64>()
        .await?
        .expect("reimbursement title");
    settle(&books, title, 2_000, "2027-03-10").await?;

    let shares = case_billing::receivable_shares(firm).await?;
    let own: Vec<_> = shares
        .iter()
        .filter(|share| share.title_id == title)
        .map(|share| {
            (
                share.case_id,
                share.invoiced_cents,
                share.received_cents,
                share.open_cents,
            )
        })
        .collect();
    assert_eq!(own, [(Some(books.case_b), 3_000, 2_000, 1_000)]);
    Ok(())
}

/// Hours that must not be billed and an expense without a receipt, next to the ones that are waiting.
async fn ineligible(books: &Books) -> laravel::Result<()> {
    time_entry(books, books.case_c, 11_000, "2027-02-01", (false, "aprovado")).await?;
    time_entry(books, books.case_c, 13_000, "2027-02-01", (true, "enviado")).await?;
    expense_without_receipt(books, books.case_c, "2027-02-22", 17_000).await?;
    Ok(())
}

/// A case without a client, with an hour of R$ 200 and expenses of R$ 120.
async fn without_client(books: &Books) -> laravel::Result<i64> {
    let lone = create!(LegalCase::factory() {
        firm_id: books.firm.id,
        contact_id: None,
        responsible_user_id: Some(books.admin.id),
    })
    .await?;
    approved_hour(books, lone.id, 20_000).await?;
    expense(books, lone.id, "2027-02-23", 5_000).await?;
    expense_without_receipt(books, lone.id, "2027-02-23", 7_000).await?;
    Ok(lone.id)
}

/// Minutes, fees and expenses of each case, in the queues and in the list of what lacks something.
async fn on_invoicing_screen(firm_id: i64) -> laravel::Result<BTreeMap<i64, [i64; 3]>> {
    let mut queued = BTreeMap::<i64, [i64; 3]>::new();
    for row in invoicing::queue(firm_id).await? {
        let sums = queued.entry(row.legal_case_id).or_default();
        sums[0] += i64::from(row.minutes);
        sums[1] += row.amount_cents.parse::<i64>().expect("cents");
    }
    for row in invoicing::expense_queue(firm_id).await? {
        queued.entry(row.legal_case_id).or_default()[2] += row.amount_cents.parse::<i64>().expect("cents");
    }
    for row in invoicing::blocked(firm_id).await? {
        let sums = queued.entry(row.legal_case_id).or_default();
        let amount = row.amount_cents.parse::<i64>().expect("cents");
        sums[0] += i64::from(row.minutes.unwrap_or_default());
        sums[if row.kind == "tempo" { 1 } else { 2 }] += amount;
    }
    Ok(queued)
}

#[laravel::test]
async fn unbilled_sums_equal_the_invoicing_screen_case_by_case(app: Application) -> laravel::Result<()> {
    let books = books().await?;
    ineligible(&books).await?;
    approved_hour(&books, books.case_a, 1_001).await?;
    let lone = without_client(&books).await?;
    let queued = on_invoicing_screen(books.firm.id).await?;
    assert_eq!(queued[&lone][1..], [20_000, 12_000]);

    let listing = page(&app, &books.admin, BILLING).await?["listing"].clone();
    let rows = listing["rows"].as_array().expect("rows");
    assert!(rows.iter().any(|row| row["case_id"] == lone), "a case without a client");
    for row in rows {
        let case_id = row["case_id"].as_i64().expect("case");
        let figures = &row["figures"];
        let shown = [
            figures["minutes"].as_i64().expect("minutes"),
            cents(&figures["time_cents"]),
            cents(&figures["expense_cents"]),
        ];
        assert_eq!(
            shown,
            queued.get(&case_id).copied().unwrap_or_default(),
            "case {case_id}"
        );
    }
    assert_eq!(listing["totals"]["expense_cents"], "36000");
    Ok(())
}

//! Lookups shared by the finance tests: seeded users, memberships and categories.

use app::models::User;
use laravel::db::query;

/// A key an app has to read as "previous" in the key-rotation tests.
pub const OLD_KEY: &str = "fin-prev-key-1234567890123456789";

/// The seeded demo user whose e-mail starts with `login`.
pub async fn user(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

pub use super::members::member as member_id;

pub async fn category(firm_id: i64, code: &str) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code={code}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

/// A draft invoice for `client_id` that bills the given reimbursable expenses and no time entries.
pub async fn invoice_draft_with_expenses(
    firm_id: i64,
    admin_id: i64,
    client_id: i64,
    expense_ids: &[i64],
) -> laravel::Result<i64> {
    app::services::invoicing::create_draft_with_expenses(
        firm_id,
        client_id,
        &[],
        expense_ids,
        "2027-02-01",
        false,
        None,
        None,
        admin_id,
    )
    .await
}

/// Turns an invoice to a company into one from before #473: 4.65% of PIS, COFINS and CSLL withheld in one amount.
pub async fn as_old_invoice(firm_id: i64, invoice_id: i64) -> laravel::Result<()> {
    const OLD_RULE: &str = "WITH old AS (
            SELECT id, (gross_cents * 465 + 5000) / 10000 - csll_cents AS more FROM invoices WHERE firm_id = $1 AND id = $2
         ), titled AS (
            UPDATE finance_titles t SET amount_cents = t.amount_cents - old.more
            FROM invoices i JOIN old ON old.id = i.id WHERE t.id = i.receivable_title_id
         )
         UPDATE invoices i SET csrf_cents = old.more + i.csll_cents, csll_cents = 0, contributions_calculated = TRUE,
            net_cents = i.net_cents - old.more
         FROM old WHERE i.id = old.id";
    laravel::db::transaction(async |tx| {
        for sql in [
            "ALTER TABLE invoices DISABLE TRIGGER USER",
            "ALTER TABLE finance_titles DISABLE TRIGGER USER",
        ] {
            tx.query(sql).statement().await?;
        }
        tx.query(OLD_RULE).bind(firm_id).bind(invoice_id).update().await?;
        for sql in [
            "ALTER TABLE invoices ENABLE TRIGGER USER",
            "ALTER TABLE finance_titles ENABLE TRIGGER USER",
        ] {
            tx.query(sql).statement().await?;
        }
        Ok(())
    })
    .await
}

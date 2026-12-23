use laravel::crypt::Encrypted;
use laravel::db::FromRow;
use laravel::{crypt, db};
use serde::Serialize;

use super::Summary;

pub async fn summary(firm_id: i64, account_id: i64, from: &str, until: &str) -> laravel::Result<Summary> {
    db::query!(
        "WITH account AS (
            SELECT opening_balance_cents::numeric AS opening FROM finance_accounts WHERE firm_id = {firm_id} AND id = {account_id}
        ), balance AS (
            SELECT (a.opening + COALESCE(SUM(CASE e.direction WHEN 'entrada' THEN e.amount_cents ELSE -e.amount_cents END), 0))::text AS cents
            FROM account a LEFT JOIN finance_entries e ON e.firm_id = {firm_id} AND e.account_id = {account_id}
                AND e.occurred_on < (({until} || '-01')::date + INTERVAL '1 month') GROUP BY a.opening
        ), statement AS (
            SELECT closing_balance_cents::text AS cents, closing_balance_date::text AS balance_date FROM bank_statement_imports WHERE firm_id = {firm_id}
                AND account_id = {account_id} AND closing_balance_cents IS NOT NULL
                AND closing_balance_date >= (({from} || '-01')::date)
                AND closing_balance_date < (({until} || '-01')::date + INTERVAL '1 month')
            ORDER BY closing_balance_date DESC, id DESC LIMIT 1
        ), statement_ledger AS (
            SELECT (a.opening + COALESCE(SUM(CASE e.direction WHEN 'entrada' THEN e.amount_cents ELSE -e.amount_cents END), 0))::text AS cents
            FROM account a LEFT JOIN statement s ON TRUE LEFT JOIN finance_entries e ON e.firm_id = {firm_id}
                AND e.account_id = {account_id} AND e.occurred_on <= s.balance_date::date
            GROUP BY a.opening
        ), counts AS (
            SELECT count(*) FILTER (WHERE status = 'pendente') AS pending,
                count(*) FILTER (WHERE status = 'conciliado') AS reconciled,
                count(*) FILTER (WHERE status = 'ignorado') AS ignored
            FROM bank_statement_lines WHERE firm_id = {firm_id} AND account_id = {account_id}
                AND posted_on >= (({from} || '-01')::date) AND posted_on < (({until} || '-01')::date + INTERVAL '1 month')
        ), unmatched AS (
            SELECT count(*) AS amount FROM finance_entries e WHERE e.firm_id = {firm_id} AND e.account_id = {account_id}
                AND e.occurred_on >= (({from} || '-01')::date) AND e.occurred_on < (({until} || '-01')::date + INTERVAL '1 month')
                AND e.reverses_entry_id IS NULL
                AND NOT EXISTS (SELECT 1 FROM finance_entries r WHERE r.firm_id = e.firm_id AND r.reverses_entry_id = e.id)
                AND NOT EXISTS (SELECT 1 FROM bank_reconciliation_matches m WHERE m.firm_id = e.firm_id AND m.entry_id = e.id AND m.unmatched_at IS NULL)
        )
        SELECT balance.cents AS ledger_balance_cents,
            CASE WHEN statement.cents IS NULL THEN NULL ELSE statement_ledger.cents END AS statement_ledger_balance_cents,
            statement.cents AS statement_balance_cents, statement.balance_date AS statement_balance_date,
            CASE WHEN statement.cents IS NULL THEN NULL ELSE (statement.cents::numeric - statement_ledger.cents::numeric)::text END AS difference_cents,
            counts.pending AS pending_count, counts.reconciled AS reconciled_count, counts.ignored AS ignored_count,
            unmatched.amount AS unmatched_entry_count
        FROM balance CROSS JOIN counts CROSS JOIN unmatched LEFT JOIN statement ON TRUE
        CROSS JOIN statement_ledger"
    )
    .select_one_as::<Summary>()
    .await?
    .ok_or_else(|| laravel::abort(404))
}

/// Statement lines still waiting for reconciliation on one account.
#[derive(Debug, Serialize, FromRow)]
pub struct PendingAccount {
    pub account_id: i64,
    pub account_name: String,
    pub pending_count: i64,
    pub first_month: String,
    pub last_month: String,
}

/// Every account with pending lines, with the months they cover; [`summary`] counts the same lines.
pub async fn pending_by_account(firm_id: i64) -> laravel::Result<Vec<PendingAccount>> {
    db::query!(
        "SELECT a.id AS account_id, a.name AS account_name, count(*) AS pending_count,
            to_char(min(l.posted_on), 'YYYY-MM') AS first_month, to_char(max(l.posted_on), 'YYYY-MM') AS last_month
         FROM bank_statement_lines l JOIN finance_accounts a ON a.firm_id = l.firm_id AND a.id = l.account_id
         WHERE l.firm_id = {firm_id} AND l.status = 'pendente'
         GROUP BY a.id, a.name ORDER BY a.name, a.id"
    )
    .select_as::<PendingAccount>()
    .await
}

pub async fn rotate_memos() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.bank_statement_memo_rotation = 'on'")
            .statement()
            .await?;
        let rows = tx
            .query("SELECT firm_id, id, memo_encrypted FROM bank_statement_lines ORDER BY firm_id, id FOR UPDATE")
            .select_as::<(i64, i64, Encrypted<String>)>()
            .await?;
        let mut count = 0;
        for (firm_id, line_id, memo) in rows {
            if memo.uses_previous_key() {
                let encrypted = crypt::encrypt_string(memo.as_str())?;
                tx.query("UPDATE bank_statement_lines SET memo_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(encrypted)
                    .bind(firm_id)
                    .bind(line_id)
                    .update()
                    .await?;
                count += 1;
            }
        }
        Ok(count)
    })
    .await
}

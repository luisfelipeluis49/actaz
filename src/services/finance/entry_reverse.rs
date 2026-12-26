use laravel::crypt::{self};
use laravel::db::{self, Transaction};
use serde_json::json;

use super::*;
use crate::services::case_expenses;

pub async fn reverse_entry(
    firm_id: i64,
    id: i64,
    reason: &str,
    created_by: i64,
    audit_user_id: i64,
    occurred_on: &str,
) -> laravel::Result<i64> {
    db::transaction(async |tx| reverse_entry_tx(tx, firm_id, id, reason, created_by, audit_user_id, occurred_on).await)
        .await
}

pub(crate) struct ReverseEntryText<'a> {
    pub reason: &'a str,
    pub description: &'a str,
}

pub(crate) async fn reverse_entry_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    id: i64,
    reason: &str,
    created_by: i64,
    audit_user_id: i64,
    occurred_on: &str,
) -> laravel::Result<i64> {
    reverse_entry_tx_with_text(
        tx,
        firm_id,
        id,
        ReverseEntryText {
            reason,
            description: "Estorno de lançamento",
        },
        created_by,
        audit_user_id,
        occurred_on,
    )
    .await
}

/// What one reversal writes: ids, actor, date and the encrypted texts.
struct Reversal<'a> {
    firm_id: i64,
    id: i64,
    created_by: i64,
    occurred_on: &'a str,
    description: String,
    reason: String,
}

/// (id, account_id, category_id, amount_cents, direction) of an entry being reversed.
type Original = (i64, i64, i64, i64, String);

pub(crate) async fn reverse_entry_tx_with_text(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    id: i64,
    text: ReverseEntryText<'_>,
    created_by: i64,
    audit_user_id: i64,
    occurred_on: &str,
) -> laravel::Result<i64> {
    if text.reason.trim().is_empty() || text.reason.chars().count() > 160 {
        return Err(invalid_field(
            "reason",
            "Informe um motivo para o estorno (até 160 caracteres).",
        ));
    }
    ensure_open_tx(tx, firm_id, "occurred_on", occurred_on).await?;
    let snapshot = reversal_snapshot_tx(tx, firm_id, id).await?;
    ensure_not_client_fund_entry_tx(tx, firm_id, id).await?;
    lock_reversal_rows_tx(tx, firm_id, &snapshot).await?;
    let originals = load_originals_tx(tx, firm_id, id, snapshot.2).await?;
    ensure_reversible_tx(tx, firm_id, &originals).await?;
    let reversal_group = new_reversal_group_tx(tx, originals.len()).await?;
    let reversal = Reversal {
        firm_id,
        id,
        created_by,
        occurred_on,
        description: crypt::encrypt_string(text.description)?,
        reason: crypt::encrypt_string(text.reason)?,
    };
    let reversal_id = insert_reversals_tx(tx, &reversal, originals, reversal_group.as_deref()).await?;
    case_expenses::reopen_refunded_expense_tx(tx, firm_id, case_expenses::UndoneRefund::Entry(id)).await?;
    audit_reversed_tx(tx, firm_id, audit_user_id, (id, reversal_id)).await?;
    Ok(reversal_id)
}

/// A transfer's two sides share one new group id.
async fn new_reversal_group_tx(tx: &mut Transaction<'_>, entries: usize) -> laravel::Result<Option<String>> {
    if entries != 2 {
        return Ok(None);
    }
    let group = tx.query("SELECT gen_random_uuid()::text").scalar::<String>().await?;
    Ok(Some(group.ok_or_else(|| laravel::abort(500))?))
}

async fn audit_reversed_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    (id, reversal_id): (i64, i64),
) -> laravel::Result<()> {
    let event = AuditEvent {
        firm_id,
        user_id,
        action: "finance.entry.reversed",
        subject_type: "FinanceEntry",
        subject_id: Some(reversal_id),
        subject_key: None,
        metadata: json!({"reverses_entry_id": id}),
    };
    audit_tx(tx, event).await
}

/// (account, category, transfer group) of the entry being reversed.
async fn reversal_snapshot_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    id: i64,
) -> laravel::Result<(i64, i64, Option<String>)> {
    tx.query(
        "SELECT account_id, category_id, transfer_group_id::text FROM finance_entries WHERE firm_id = $1 AND id = $2",
    )
    .bind(firm_id)
    .bind(id)
    .select_one_as::<(i64, i64, Option<String>)>()
    .await?
    .ok_or_else(|| laravel::abort(404))
}

/// Client-fund entries can only be reversed through their receipt or statement reversal.
async fn ensure_not_client_fund_entry_tx(tx: &mut Transaction<'_>, firm_id: i64, id: i64) -> laravel::Result<()> {
    let client_fund_entry = tx
        .query(
            "SELECT EXISTS(
                SELECT 1 FROM finance_entries target WHERE target.firm_id=$1 AND target.id=$2 AND (
                    target.id IN (
                        SELECT r.entry_id FROM client_fund_receipts r WHERE r.firm_id=$1
                        UNION SELECT i.payout_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1
                        UNION SELECT i.fee_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1 AND i.fee_entry_id IS NOT NULL
                        UNION SELECT i.fee_liability_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1 AND i.fee_liability_entry_id IS NOT NULL
                        UNION SELECT i.expense_liability_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1 AND i.expense_liability_entry_id IS NOT NULL
                        UNION SELECT i.tax_liability_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1 AND i.tax_liability_entry_id IS NOT NULL
                        UNION SELECT e.entry_id FROM client_fund_statement_expenses e WHERE e.firm_id=$1
                    ) OR target.reverses_entry_id IN (
                        SELECT r.entry_id FROM client_fund_receipts r WHERE r.firm_id=$1
                        UNION SELECT i.payout_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1
                        UNION SELECT i.fee_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1 AND i.fee_entry_id IS NOT NULL
                        UNION SELECT i.fee_liability_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1 AND i.fee_liability_entry_id IS NOT NULL
                        UNION SELECT i.expense_liability_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1 AND i.expense_liability_entry_id IS NOT NULL
                        UNION SELECT i.tax_liability_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1 AND i.tax_liability_entry_id IS NOT NULL
                        UNION SELECT e.entry_id FROM client_fund_statement_expenses e WHERE e.firm_id=$1
                    )
                )
            ) AND current_setting('actaz.client_fund_reversal',true) IS DISTINCT FROM 'on'",
        )
        .bind(firm_id)
        .bind(id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if client_fund_entry {
        return Err(invalid_field(
            "reason",
            "Lançamentos de valores de terceiros só podem ser estornados pela reversão do recibo ou da prestação de contas.",
        ));
    }
    Ok(())
}

/// Takes shared locks on the firm, the category and every account the reversal touches.
async fn lock_reversal_rows_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    snapshot: &(i64, i64, Option<String>),
) -> laravel::Result<()> {
    tx.query("SELECT legal_form FROM firms WHERE id = $1 FOR SHARE")
        .bind(firm_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    tx.query("SELECT id FROM finance_categories WHERE firm_id = $1 AND id = $2 FOR SHARE")
        .bind(firm_id)
        .bind(snapshot.1)
        .select_as::<(i64,)>()
        .await?;
    let account_ids = if let Some(group) = &snapshot.2 {
        tx.query("SELECT DISTINCT account_id FROM finance_entries WHERE firm_id = $1 AND transfer_group_id::text = $2 ORDER BY account_id")
            .bind(firm_id)
            .bind(group)
            .select_as::<(i64,)>()
            .await?
            .into_iter()
            .map(|row| row.0)
            .collect::<Vec<_>>()
    } else {
        vec![snapshot.0]
    };
    for account_id in account_ids {
        tx.query("SELECT id FROM finance_accounts WHERE firm_id = $1 AND id = $2 FOR SHARE")
            .bind(firm_id)
            .bind(account_id)
            .select_as::<(i64,)>()
            .await?;
    }
    Ok(())
}

/// The entry, or both sides of its transfer, locked for update in id order; it must include `id`.
async fn load_originals_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    id: i64,
    transfer_group: Option<String>,
) -> laravel::Result<Vec<Original>> {
    let originals = if let Some(group) = transfer_group {
        tx.query("SELECT id, account_id, category_id, amount_cents, direction FROM finance_entries WHERE firm_id = $1 AND transfer_group_id::text = $2 ORDER BY id FOR UPDATE")
            .bind(firm_id)
            .bind(group)
            .select_as::<Original>()
            .await?
    } else {
        tx.query("SELECT id, account_id, category_id, amount_cents, direction FROM finance_entries WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(id)
            .select_as::<Original>()
            .await?
    };
    if !originals.iter().any(|row| row.0 == id) {
        return Err(laravel::abort(404));
    }
    Ok(originals)
}

/// A reversal needs no live title settlement, no earlier reversal and no bank match in an open month.
async fn ensure_reversible_tx(tx: &mut Transaction<'_>, firm_id: i64, originals: &[Original]) -> laravel::Result<()> {
    let settled = "SELECT EXISTS (SELECT 1 FROM finance_title_settlements WHERE firm_id = $1 AND entry_id = $2 AND reversed_by_entry_id IS NULL)";
    if any_original_tx(tx, firm_id, originals, settled).await? {
        return Err(invalid_field(
            "reason",
            "Esta baixa deve ser estornada pela tela do título.",
        ));
    }
    let reversed = "SELECT EXISTS (SELECT 1 FROM finance_entries WHERE firm_id = $1 AND reverses_entry_id = $2)";
    if any_original_tx(tx, firm_id, originals, reversed).await? {
        return Err(invalid_field("reason", "Este lançamento já foi estornado."));
    }
    for (original_id, ..) in originals {
        ensure_unmatched_tx(tx, firm_id, *original_id, "reason").await?;
    }
    Ok(())
}

/// A reconciled entry is reversed after its match is undone. A match with a line of a closed month stays: the entry did
/// pass through the bank, and its reversal is the correction (ADR 0100).
pub(super) async fn ensure_unmatched_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    entry_id: i64,
    field: &str,
) -> laravel::Result<()> {
    let matched = tx
        .query(
            "SELECT EXISTS (SELECT 1 FROM bank_reconciliation_matches m
                 JOIN bank_statement_lines l ON l.firm_id = m.firm_id AND l.id = m.line_id
                 WHERE m.firm_id = $1 AND m.entry_id = $2 AND m.unmatched_at IS NULL
                   AND NOT finance_month_is_closed(m.firm_id, l.posted_on))",
        )
        .bind(firm_id)
        .bind(entry_id)
        .scalar::<bool>()
        .await?;
    if matched.unwrap_or(false) {
        let said = "Desfaça a conciliação bancária antes de estornar este lançamento.";
        return Err(invalid_field(field, said));
    }
    Ok(())
}

/// Whether the `(firm_id, entry_id)` existence query holds for any of the entries.
async fn any_original_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    originals: &[Original],
    exists_sql: &'static str,
) -> laravel::Result<bool> {
    for (original_id, ..) in originals {
        let found = tx
            .query(exists_sql)
            .bind(firm_id)
            .bind(original_id)
            .scalar::<bool>()
            .await?;
        if found.unwrap_or(false) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Inserts the opposite entry for each original; returns the reversal of the entry that was asked for.
async fn insert_reversals_tx(
    tx: &mut Transaction<'_>,
    reversal: &Reversal<'_>,
    originals: Vec<Original>,
    reversal_group: Option<&str>,
) -> laravel::Result<i64> {
    let mut clicked_reversal_id = None;
    for (original_id, account_id, category_id, amount_cents, direction) in originals {
        let reverse_direction = if direction == "entrada" { "saida" } else { "entrada" };
        let reversal_id = tx
            .query(
                "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
                 occurred_on, competence_month, description, created_by, reverses_entry_id,
                 reversal_reason_encrypted, transfer_group_id, corrects_month)
                 VALUES ($1, $2, $3, $4, $5, $6::date, date_trunc('month', $6::date)::date, $7, $8, $9, $10, $11::uuid,
                     closed_month_of_entry($1, $9))
                 RETURNING id",
            )
            .bind(reversal.firm_id)
            .bind(account_id)
            .bind(category_id)
            .bind(amount_cents)
            .bind(reverse_direction)
            .bind(reversal.occurred_on)
            .bind(&reversal.description)
            .bind(reversal.created_by)
            .bind(original_id)
            .bind(&reversal.reason)
            .bind(reversal_group)
            .insert_returning_id()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
        if original_id == reversal.id {
            clicked_reversal_id = Some(reversal_id);
        }
    }
    clicked_reversal_id.ok_or_else(|| laravel::abort(500))
}

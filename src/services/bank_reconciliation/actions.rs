use laravel::db::{self, Transaction};
use serde_json::json;

use super::STATEMENT_LINES;
use super::helpers::{audit, invalid};
use crate::services::finance;
use crate::services::finance::NewEntry;
use crate::support::lenient_encrypted::LenientEncrypted;

/// Statement line row as read for entry creation: account, posted date, signed amount, memo.
type LineRow = (i64, String, i64, LenientEncrypted<String>);

pub async fn confirm_match(
    firm_id: i64,
    line_id: i64,
    entry_id: i64,
    matched_by: i64,
    audit_user_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let initial = tx.query("SELECT account_id FROM bank_statement_lines WHERE firm_id = $1 AND id = $2")
            .bind(firm_id).bind(line_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
        let entry = tx.query("SELECT category_id, account_id FROM finance_entries WHERE firm_id = $1 AND id = $2")
            .bind(firm_id).bind(entry_id).select_one_as::<(i64, i64)>().await?.ok_or_else(|| laravel::abort(404))?;
        tx.query("SELECT id FROM firms WHERE id = $1 FOR SHARE").bind(firm_id).select_as::<(i64,)>().await?;
        tx.query("SELECT id FROM finance_categories WHERE firm_id = $1 AND id = $2 FOR SHARE")
            .bind(firm_id).bind(entry.0).select_as::<(i64,)>().await?;
        tx.query("SELECT id FROM finance_accounts WHERE firm_id = $1 AND id = $2 FOR SHARE")
            .bind(firm_id).bind(initial).select_as::<(i64,)>().await?;
        tx.query("SELECT id FROM finance_entries WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id).bind(entry_id).select_as::<(i64,)>().await?;
        let line = tx.query("SELECT account_id, amount_cents, status FROM bank_statement_lines WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id).bind(line_id).select_one_as::<(i64, i64, String)>().await?.ok_or_else(|| laravel::abort(404))?;
        let target = tx.query("SELECT account_id, amount_cents, direction, reverses_entry_id FROM finance_entries WHERE firm_id = $1 AND id = $2")
            .bind(firm_id).bind(entry_id).select_one_as::<(i64, i64, String, Option<i64>)>().await?.ok_or_else(|| laravel::abort(404))?;
        if line.2 != "pendente" || line.0 != target.0 || line.1.checked_abs() != Some(target.1)
            || (line.1 > 0) != (target.2 == "entrada") || target.3.is_some() {
            return Err(invalid("entry_id", "O lançamento não corresponde a esta linha bancária."));
        }
        tx.query("INSERT INTO bank_reconciliation_matches (firm_id, account_id, line_id, entry_id, matched_by) VALUES ($1, $2, $3, $4, $5)")
            .bind(firm_id).bind(initial).bind(line_id).bind(entry_id).bind(matched_by).insert().await?;
        audit(tx, firm_id, audit_user_id, "bank_reconciliation.matched", "BankStatementLine", line_id,
            json!({"kind":"match", "entry_id":entry_id})).await?;
        Ok(())
    }).await
}

/// The category of the entry that a statement line becomes. `income_refund`: see [`finance::create_manual_entry`].
#[derive(Clone, Copy)]
pub struct LineCategory {
    pub id: i64,
    pub income_refund: bool,
}

pub async fn create_from_line(
    firm_id: i64,
    line_id: i64,
    category: LineCategory,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    db::transaction(async |tx| create_from_line_tx(tx, firm_id, line_id, category, created_by, audit_user_id).await)
        .await
}

/// The entry takes the words of the bank. Nobody can post an entry under words that cannot be read.
fn memo_of(line_id: i64, line: &LineRow) -> laravel::Result<String> {
    match line.3.read(STATEMENT_LINES, line_id) {
        Ok(Some(memo)) => Ok(memo.clone()),
        _ => Err(invalid(
            "line_id",
            "A descrição desta linha está ilegível. Lance o movimento no livro-caixa e concilie com esta linha.",
        )),
    }
}

async fn create_from_line_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    line_id: i64,
    category: LineCategory,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    let line = tx.query("SELECT account_id, posted_on::text, amount_cents, memo_encrypted FROM bank_statement_lines WHERE firm_id = $1 AND id = $2")
        .bind(firm_id).bind(line_id).select_one_as::<LineRow>().await?.ok_or_else(|| laravel::abort(404))?;
    let entry_id = create_entry_for_line_tx(
        tx,
        firm_id,
        (&line, memo_of(line_id, &line)?),
        category,
        created_by,
        audit_user_id,
    )
    .await?;
    lock_pending_line_tx(tx, firm_id, line_id, entry_id).await?;
    tx.query("INSERT INTO bank_reconciliation_matches (firm_id, account_id, line_id, entry_id, matched_by) VALUES ($1, $2, $3, $4, $5)")
        .bind(firm_id).bind(line.0).bind(line_id).bind(entry_id).bind(created_by).insert().await?;
    audit(
        tx,
        firm_id,
        audit_user_id,
        "bank_reconciliation.created_entry",
        "BankStatementLine",
        line_id,
        json!({"kind":"entry_created", "entry_id":entry_id}),
    )
    .await?;
    Ok(entry_id)
}

async fn lock_pending_line_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    line_id: i64,
    entry_id: i64,
) -> laravel::Result<()> {
    tx.query("SELECT id FROM finance_entries WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(entry_id)
        .select_as::<(i64,)>()
        .await?;
    let status = tx
        .query("SELECT status FROM bank_statement_lines WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(line_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if status != "pendente" {
        return Err(invalid("line_id", "Esta linha bancária não está pendente."));
    }
    Ok(())
}

/// Books a finance entry mirroring the statement line: positive amounts are income, negative are expenses.
async fn create_entry_for_line_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    (line, description): (&LineRow, String),
    category: LineCategory,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    let direction = if line.2 > 0 { "entrada" } else { "saida" };
    let amount_cents = line
        .2
        .checked_abs()
        .ok_or_else(|| invalid("amount", "O valor da linha é inválido."))?;
    // A line of a closed month is booked today, in the open month, and refers to the closed one.
    let occurred_on = finance::booking_day_tx(tx, firm_id, &line.1).await?;
    let corrects = (occurred_on != line.1).then(|| finance::first_of_month(&line.1));
    finance::ensure_manual_entry_allowed(tx, firm_id, category.id, (direction, category.income_refund)).await?;
    finance::post_entry_tx(
        tx,
        firm_id,
        NewEntry {
            account_id: line.0,
            category_id: category.id,
            amount_cents,
            direction,
            occurred_on: &occurred_on,
            competence_month: &finance::first_of_month(&occurred_on),
            description: &description,
            contact_id: None,
            legal_case_id: None,
            created_by,
            audit_user_id,
        },
        corrects.as_deref(),
    )
    .await
}

/// What is ignored or reconciled in a closed month stays. Only the match with an entry that is itself in an open month
/// can be undone: it changes no figure of the closed one.
async fn ensure_line_month_open_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    line_id: i64,
    entry_id: Option<i64>,
) -> laravel::Result<()> {
    let posted_on = tx
        .query(
            "SELECT posted_on::text FROM bank_statement_lines l WHERE firm_id = $1 AND id = $2
             AND NOT EXISTS (SELECT 1 FROM finance_entries e
                 WHERE e.firm_id = l.firm_id AND e.id = $3 AND NOT finance_month_is_closed(e.firm_id, e.occurred_on))",
        )
        .bind(firm_id)
        .bind(line_id)
        .bind(entry_id)
        .scalar::<String>()
        .await?;
    let Some(posted_on) = posted_on else { return Ok(()) };
    let way_out = if entry_id.is_some() {
        "Estorne o lançamento em um mês aberto ou peça a um administrador para reabrir o mês."
    } else {
        finance::ASK_ADMINISTRATOR
    };
    finance::ensure_open_or_tx(tx, firm_id, ("line_id", &posted_on), way_out).await
}

pub async fn ignore_line(
    firm_id: i64,
    line_id: i64,
    reason: &str,
    ignored: bool,
    audit_user_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| ignore_line_tx(tx, firm_id, line_id, reason, ignored, audit_user_id).await).await
}

async fn ignore_line_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    line_id: i64,
    reason: &str,
    ignored: bool,
    audit_user_id: i64,
) -> laravel::Result<()> {
    lock_line_account_tx(tx, firm_id, line_id).await?;
    let status = tx
        .query("SELECT status FROM bank_statement_lines WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(line_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let (new_status, new_reason) = ignore_transition(&status, ignored, reason)?;
    ensure_line_month_open_tx(tx, firm_id, line_id, None).await?;
    tx.query("UPDATE bank_statement_lines SET status = $1, ignored_reason = $2 WHERE firm_id = $3 AND id = $4")
        .bind(new_status)
        .bind(new_reason)
        .bind(firm_id)
        .bind(line_id)
        .update()
        .await?;
    audit(
        tx,
        firm_id,
        audit_user_id,
        ignore_audit_action(ignored),
        "BankStatementLine",
        line_id,
        json!({"kind":new_status}),
    )
    .await?;
    Ok(())
}

/// Locks the firm, the line's account and the line's owning account row before a status change.
async fn lock_line_account_tx(tx: &mut Transaction<'_>, firm_id: i64, line_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id = $1 FOR SHARE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?;
    let line = tx
        .query("SELECT account_id FROM bank_statement_lines WHERE firm_id = $1 AND id = $2")
        .bind(firm_id)
        .bind(line_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    tx.query("SELECT id FROM finance_accounts WHERE firm_id = $1 AND id = $2 FOR SHARE")
        .bind(firm_id)
        .bind(line)
        .select_as::<(i64,)>()
        .await?;
    Ok(())
}

/// Returns the new status and ignore reason for a line, or the error when the line is not in a valid state.
fn ignore_transition<'a>(
    status: &str,
    ignored: bool,
    reason: &'a str,
) -> laravel::Result<(&'static str, Option<&'a str>)> {
    if !ignored {
        if status != "ignorado" {
            return Err(invalid("line_id", "Somente linhas ignoradas podem ser reativadas."));
        }
        return Ok(("pendente", None));
    }
    if status != "pendente" {
        return Err(invalid("line_id", "Somente linhas pendentes podem ser ignoradas."));
    }
    if reason.trim().is_empty() || reason.chars().count() > 160 {
        return Err(invalid("reason", "Informe um motivo com até 160 caracteres."));
    }
    Ok(("ignorado", Some(reason.trim())))
}

fn ignore_audit_action(ignored: bool) -> &'static str {
    if ignored {
        "bank_reconciliation.ignored"
    } else {
        "bank_reconciliation.unignored"
    }
}

pub async fn unmatch(firm_id: i64, line_id: i64, unmatched_by: i64, audit_user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let current = tx.query("SELECT account_id FROM bank_statement_lines WHERE firm_id = $1 AND id = $2")
            .bind(firm_id).bind(line_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
        let target = tx.query("SELECT m.entry_id, e.category_id, e.account_id FROM bank_reconciliation_matches m JOIN finance_entries e ON e.firm_id = m.firm_id AND e.id = m.entry_id WHERE m.firm_id = $1 AND m.line_id = $2 AND m.unmatched_at IS NULL")
            .bind(firm_id).bind(line_id).select_one_as::<(i64, i64, i64)>().await?.ok_or_else(|| invalid("line_id", "Esta linha não possui conciliação ativa."))?;
        tx.query("SELECT id FROM firms WHERE id = $1 FOR SHARE").bind(firm_id).select_as::<(i64,)>().await?;
        tx.query("SELECT id FROM finance_categories WHERE firm_id = $1 AND id = $2 FOR SHARE").bind(firm_id).bind(target.1).select_as::<(i64,)>().await?;
        tx.query("SELECT id FROM finance_accounts WHERE firm_id = $1 AND id = $2 FOR SHARE").bind(firm_id).bind(current).select_as::<(i64,)>().await?;
        tx.query("SELECT id FROM finance_entries WHERE firm_id = $1 AND id = $2 FOR UPDATE").bind(firm_id).bind(target.0).select_as::<(i64,)>().await?;
        tx.query("SELECT id FROM bank_statement_lines WHERE firm_id = $1 AND id = $2 FOR UPDATE").bind(firm_id).bind(line_id).select_as::<(i64,)>().await?;
        ensure_line_month_open_tx(tx, firm_id, line_id, Some(target.0)).await?;
        let match_id = tx.query("SELECT id FROM bank_reconciliation_matches WHERE firm_id = $1 AND line_id = $2 AND unmatched_at IS NULL FOR UPDATE")
            .bind(firm_id).bind(line_id).scalar::<i64>().await?.ok_or_else(|| invalid("line_id", "Esta conciliação já foi desfeita."))?;
        tx.query("UPDATE bank_reconciliation_matches SET unmatched_by = $1, unmatched_at = now() WHERE firm_id = $2 AND id = $3")
            .bind(unmatched_by).bind(firm_id).bind(match_id).update().await?;
        tx.query("UPDATE bank_statement_lines SET status = 'pendente' WHERE firm_id = $1 AND id = $2")
            .bind(firm_id).bind(line_id).update().await?;
        audit(tx, firm_id, audit_user_id, "bank_reconciliation.unmatched", "BankStatementLine", line_id,
            json!({"kind":"unmatch", "match_id":match_id, "entry_id":target.0})).await?;
        Ok(())
    }).await
}

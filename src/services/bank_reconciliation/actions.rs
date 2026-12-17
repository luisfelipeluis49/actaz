use laravel::crypt::Encrypted;
use laravel::db;
use serde_json::json;

use super::helpers::{audit, invalid};
use crate::services::finance;
use crate::services::finance::NewEntry;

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

pub async fn create_from_line(
    firm_id: i64,
    line_id: i64,
    category_id: i64,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    db::transaction(async |tx| {
        let line = tx.query("SELECT account_id, posted_on::text, amount_cents, memo_encrypted FROM bank_statement_lines WHERE firm_id = $1 AND id = $2")
            .bind(firm_id).bind(line_id).select_one_as::<(i64, String, i64, Encrypted<String>)>().await?.ok_or_else(|| laravel::abort(404))?;
        let direction = if line.2 > 0 { "entrada" } else { "saida" };
        let amount_cents = line.2.checked_abs().ok_or_else(|| invalid("amount", "O valor da linha é inválido."))?;
        let competence_month = format!("{}-01", &line.1[..7]);
        let description = line.3.as_str().to_owned();
        finance::ensure_manual_entry_category_allowed(tx, firm_id, category_id).await?;
        let entry_id = finance::create_entry_tx(tx, firm_id, NewEntry {
            account_id: line.0,
            category_id,
            amount_cents,
            direction,
            occurred_on: &line.1,
            competence_month: &competence_month,
            description: &description,
            contact_id: None,
            legal_case_id: None,
            created_by,
            audit_user_id,
        }).await?;
        tx.query("SELECT id FROM finance_entries WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id).bind(entry_id).select_as::<(i64,)>().await?;
        let status = tx.query("SELECT status FROM bank_statement_lines WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id).bind(line_id).scalar::<String>().await?.ok_or_else(|| laravel::abort(404))?;
        if status != "pendente" {
            return Err(invalid("line_id", "Esta linha bancária não está pendente."));
        }
        tx.query("INSERT INTO bank_reconciliation_matches (firm_id, account_id, line_id, entry_id, matched_by) VALUES ($1, $2, $3, $4, $5)")
            .bind(firm_id).bind(line.0).bind(line_id).bind(entry_id).bind(created_by).insert().await?;
        audit(tx, firm_id, audit_user_id, "bank_reconciliation.created_entry", "BankStatementLine", line_id,
            json!({"kind":"entry_created", "entry_id":entry_id})).await?;
        Ok(entry_id)
    }).await
}

pub async fn ignore_line(
    firm_id: i64,
    line_id: i64,
    reason: &str,
    ignored: bool,
    audit_user_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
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
        let status = tx
            .query("SELECT status FROM bank_statement_lines WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(line_id)
            .scalar::<String>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let (new_status, new_reason) = if ignored {
            if status != "pendente" {
                return Err(invalid("line_id", "Somente linhas pendentes podem ser ignoradas."));
            }
            if reason.trim().is_empty() || reason.chars().count() > 160 {
                return Err(invalid("reason", "Informe um motivo com até 160 caracteres."));
            }
            ("ignorado", Some(reason.trim()))
        } else {
            if status != "ignorado" {
                return Err(invalid("line_id", "Somente linhas ignoradas podem ser reativadas."));
            }
            ("pendente", None)
        };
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
            if ignored {
                "bank_reconciliation.ignored"
            } else {
                "bank_reconciliation.unignored"
            },
            "BankStatementLine",
            line_id,
            json!({"kind":new_status}),
        )
        .await?;
        Ok(())
    })
    .await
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

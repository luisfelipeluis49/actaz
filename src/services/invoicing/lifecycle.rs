use crate::services::finance;
use laravel::crypt;
use laravel::db::{self, Transaction};
use serde_json::json;

use super::{audit_tx, field_error, lock_firm};

pub async fn cancel(firm_id: i64, invoice_id: i64, reason: &str, audit_user_id: i64) -> laravel::Result<()> {
    if reason.trim().is_empty() || reason.chars().count() > 160 {
        return Err(field_error(
            "reason",
            "Informe o motivo do cancelamento (até 160 caracteres).",
        ));
    }
    let encrypted_reason = crypt::encrypt_string(reason.trim())?;
    db::transaction(async |tx| {
        cancel_invoice_tx(tx, firm_id, invoice_id, reason, &encrypted_reason, audit_user_id).await
    })
    .await
}

/// Cancels the invoice's fee and expense titles.
async fn cancel_titles_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    titles: [Option<i64>; 2],
    reason: &str,
    encrypted_reason: &str,
    audit_user_id: i64,
) -> laravel::Result<()> {
    for title in titles.into_iter().flatten() {
        finance::cancel_title_in_transaction_with_encrypted_reason(
            tx,
            firm_id,
            title,
            reason,
            encrypted_reason,
            audit_user_id,
        )
        .await?;
    }
    Ok(())
}

async fn cancel_invoice_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    reason: &str,
    encrypted_reason: &String,
    audit_user_id: i64,
) -> laravel::Result<()> {
    lock_firm(tx, firm_id).await?;
    let (receivable, expense_receivable) = emitted_invoice_titles(tx, firm_id, invoice_id).await?;
    ensure_months_open_tx(tx, firm_id, invoice_id).await?;
    crate::services::nfse::ensure_invoice_cancellable_tx(tx, firm_id, invoice_id).await?;
    tx.query("SELECT set_config('actaz.invoice_cancel','on',true)")
        .statement()
        .await?;
    cancel_titles_tx(
        tx,
        firm_id,
        [receivable, expense_receivable],
        reason,
        encrypted_reason,
        audit_user_id,
    )
    .await?;
    mark_invoice_cancelled_tx(tx, firm_id, invoice_id, encrypted_reason, audit_user_id).await
}

/// The fee is in the month of the competence, and the withheld taxes are in the month of the issue.
async fn ensure_months_open_tx(tx: &mut Transaction<'_>, firm_id: i64, invoice_id: i64) -> laravel::Result<()> {
    let (competence, issued) = tx
        .query("SELECT competence_month::text,issued_on::text FROM invoices WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(invoice_id)
        .select_one_as::<(String, Option<String>)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    for day in [Some(competence), issued].into_iter().flatten() {
        finance::ensure_open_or_tx(tx, firm_id, ("reason", &day), finance::ASK_ADMINISTRATOR).await?;
    }
    Ok(())
}

async fn mark_invoice_cancelled_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    encrypted_reason: &String,
    audit_user_id: i64,
) -> laravel::Result<()> {
    tx.query("UPDATE invoices SET status='cancelada',cancellation_reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
        .bind(encrypted_reason)
        .bind(firm_id)
        .bind(invoice_id)
        .update()
        .await?;
    let metadata = json!({"kind":"invoice"});
    audit_tx(
        tx,
        firm_id,
        audit_user_id,
        "finance.invoice.cancelled",
        invoice_id,
        metadata,
    )
    .await
}

/// Locks an emitted invoice and returns its receivable and expense-receivable title ids.
async fn emitted_invoice_titles(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
) -> laravel::Result<(Option<i64>, Option<i64>)> {
    let invoice = tx
        .query("SELECT status,receivable_title_id,expense_receivable_title_id FROM invoices WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(invoice_id)
        .select_one_as::<(String, Option<i64>, Option<i64>)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if invoice.0 != "emitida" {
        return Err(laravel::abort(404));
    }
    Ok((invoice.1, invoice.2))
}

pub async fn delete_draft(firm_id: i64, invoice_id: i64, audit_user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| delete_draft_tx(tx, firm_id, invoice_id, audit_user_id).await).await
}

async fn delete_draft_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    audit_user_id: i64,
) -> laravel::Result<()> {
    lock_firm(tx, firm_id).await?;
    ensure_deletable_draft(tx, firm_id, invoice_id).await?;
    remove_draft_rows(tx, firm_id, invoice_id).await?;
    audit_tx(
        tx,
        firm_id,
        audit_user_id,
        "finance.invoice.draft_deleted",
        invoice_id,
        json!({"kind":"invoice"}),
    )
    .await
}

/// Ensures the invoice is still a draft and that no open tax proceeding blocks deleting it.
async fn ensure_deletable_draft(tx: &mut Transaction<'_>, firm_id: i64, invoice_id: i64) -> laravel::Result<()> {
    let status = tx
        .query("SELECT status FROM invoices WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(invoice_id)
        .select_one_as::<(String,)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if status.0 != "rascunho" {
        return Err(laravel::abort(404));
    }
    let tax_proceeding_open = tx
        .query("SELECT finance_tax_proceeding_open FROM firms WHERE id=$1")
        .bind(firm_id)
        .scalar::<bool>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if tax_proceeding_open {
        return Err(laravel::abort(422));
    }
    Ok(())
}

/// Releases the draft's time entries, then deletes its items and invoice row while the draft guards are on.
async fn remove_draft_rows(tx: &mut Transaction<'_>, firm_id: i64, invoice_id: i64) -> laravel::Result<()> {
    tx.query("SELECT set_config('actaz.invoice_draft_release','on',true)")
        .statement()
        .await?;
    tx.query("DELETE FROM invoice_items WHERE firm_id=$1 AND invoice_id=$2")
        .bind(firm_id)
        .bind(invoice_id)
        .delete()
        .await?;
    tx.query("UPDATE time_entries SET invoice_id=NULL WHERE firm_id=$1 AND invoice_id=$2 AND status='aprovado'")
        .bind(firm_id)
        .bind(invoice_id)
        .update()
        .await?;
    tx.query("SELECT set_config('actaz.invoice_draft_delete','on',true)")
        .statement()
        .await?;
    tx.query("DELETE FROM invoices WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(invoice_id)
        .delete()
        .await?;
    Ok(())
}

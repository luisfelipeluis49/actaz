use crate::services::finance;
use laravel::crypt::{self};
use laravel::db::{self};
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
        lock_firm(tx, firm_id).await?;
        let invoice = tx
            .query("SELECT status,receivable_title_id,expense_receivable_title_id FROM invoices WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id)
            .bind(invoice_id)
            .select_one_as::<(String, Option<i64>,Option<i64>)>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if invoice.0 != "emitida" {
            return Err(laravel::abort(404));
        }
        tx.query("SELECT set_config('actaz.invoice_cancel','on',true)")
            .statement()
            .await?;
        for title in [invoice.1,invoice.2].into_iter().flatten().collect::<Vec<_>>() {
            finance::cancel_title_in_transaction_with_encrypted_reason(
                tx, firm_id, title, reason, &encrypted_reason, audit_user_id,
            ).await?;
        }
        tx.query("UPDATE invoices SET status='cancelada',cancellation_reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(&encrypted_reason)
            .bind(firm_id)
            .bind(invoice_id)
            .update()
            .await?;
        audit_tx(
            tx,
            firm_id,
            audit_user_id,
            "finance.invoice.cancelled",
            invoice_id,
            json!({"kind":"invoice"}),
        )
        .await?;
        Ok(())
    })
    .await
}

pub async fn delete_draft(firm_id: i64, invoice_id: i64, audit_user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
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
        audit_tx(
            tx,
            firm_id,
            audit_user_id,
            "finance.invoice.draft_deleted",
            invoice_id,
            json!({"kind":"invoice"}),
        )
        .await
    })
    .await
}

use laravel::db::Transaction;
use laravel::{crypt, db};
use serde_json::json;

use super::difference::ensure_no_receivable_tx;
use super::helpers::{active_payment_entry, audit, field_error, user_can_manage_tx};
use super::write::CurrentPayment;
use crate::services::finance;

pub async fn cancel(
    firm_id: i64,
    expense_id: i64,
    reason: &str,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<()> {
    if reason.trim().is_empty() || reason.chars().count() > 160 {
        return Err(field_error(
            "reason",
            "Informe o motivo do cancelamento (até 160 caracteres).",
        ));
    }
    let encrypted_reason = crypt::encrypt_string(reason.trim())?;
    db::transaction(async |tx| {
        cancel_expense_tx(tx, firm_id, expense_id, encrypted_reason, created_by, audit_user_id).await
    })
    .await
}

/// Cancels a registered expense: reverses its payment entry, if any, and records the reason.
async fn cancel_expense_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    expense_id: i64,
    encrypted_reason: String,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<()> {
    let payment = load_cancellable_expense_tx(tx, firm_id, expense_id, audit_user_id).await?;
    if let Some(payment) = payment {
        check_payment_references_tx(tx, firm_id, &payment).await?;
        let reversed_on = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
        finance::reverse_entry_tx_with_text(
            tx,
            firm_id,
            payment.0,
            finance::ReverseEntryText {
                reason: "Estorno de despesa",
                description: "Estorno de despesa",
            },
            created_by,
            audit_user_id,
            &reversed_on,
        )
        .await?;
    }
    mark_cancelled_tx(tx, firm_id, expense_id, encrypted_reason, audit_user_id).await
}

/// Locks the firm and the expense; returns its active payment, after checking the user may cancel a paid expense.
async fn load_cancellable_expense_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    expense_id: i64,
    audit_user_id: i64,
) -> laravel::Result<Option<CurrentPayment>> {
    tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    let (_, invoice_id) = tx
        .query("SELECT id,invoice_id FROM case_expenses WHERE firm_id=$1 AND id=$2 AND status='registrada' FOR UPDATE")
        .bind(firm_id)
        .bind(expense_id)
        .select_one_as::<(i64, Option<i64>)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if invoice_id.is_some() {
        return Err(field_error("expense", "A despesa está reservada em uma fatura."));
    }
    ensure_no_receivable_tx(tx, firm_id, expense_id).await?;
    let payment = active_payment_entry(tx, firm_id, expense_id).await?;
    if payment.is_some() && !user_can_manage_tx(tx, firm_id, audit_user_id).await? {
        return Err(laravel::abort(403));
    }
    Ok(payment)
}

/// The payment's category and account must still exist in the firm before it is reversed.
async fn check_payment_references_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    payment: &CurrentPayment,
) -> laravel::Result<()> {
    tx.query("SELECT id FROM finance_categories WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(payment.2)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    tx.query("SELECT id FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(payment.1)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

/// Marks the expense as cancelled with its encrypted reason, inside the expense state guard, and audits it.
async fn mark_cancelled_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    expense_id: i64,
    encrypted_reason: String,
    audit_user_id: i64,
) -> laravel::Result<()> {
    tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
    tx.query("UPDATE case_expenses SET status='cancelada',cancellation_reason_encrypted=$1,updated_at=now() WHERE firm_id=$2 AND id=$3")
        .bind(encrypted_reason).bind(firm_id).bind(expense_id).update().await?;
    tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
    audit(
        tx,
        firm_id,
        audit_user_id,
        "finance.expense.cancelled",
        "CaseExpense",
        expense_id,
        json!({"kind":"expense"}),
    )
    .await?;
    Ok(())
}

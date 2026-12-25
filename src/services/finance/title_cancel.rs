use laravel::crypt::{self};
use laravel::db::{self, Transaction};
use serde_json::json;

use super::*;

pub async fn cancel_title(firm_id: i64, title_id: i64, reason: &str, audit_user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_firm_update_tx(tx, firm_id).await?;
        cancel_title_in_transaction(tx, firm_id, title_id, reason, audit_user_id).await
    })
    .await
}

/// Cancel a title inside a caller-owned transaction (used by atomic invoice cancellation).
pub async fn cancel_title_in_transaction(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    reason: &str,
    audit_user_id: i64,
) -> laravel::Result<()> {
    let encrypted_reason = crypt::encrypt_string(reason.trim())?;
    cancel_title_in_transaction_with_encrypted_reason(tx, firm_id, title_id, reason, &encrypted_reason, audit_user_id)
        .await
}

pub(crate) async fn cancel_title_in_transaction_with_encrypted_reason(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    reason: &str,
    encrypted_reason: &str,
    audit_user_id: i64,
) -> laravel::Result<()> {
    let (kind, status) = tx
        .query("SELECT kind,status FROM finance_titles WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(title_id)
        .select_one_as::<(String, String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    ensure_not_fee_linked_tx(tx, firm_id, title_id).await?;
    if reason.trim().is_empty() || reason.chars().count() > 160 {
        return Err(invalid_field(
            "reason",
            "Informe o motivo do cancelamento (até 160 caracteres).",
        ));
    }
    ensure_not_invoice_linked_tx(tx, firm_id, title_id).await?;
    ensure_no_active_settlements_tx(tx, firm_id, title_id, &status).await?;
    ensure_title_month_open_tx(tx, firm_id, title_id).await?;
    mark_cancelled_tx(tx, firm_id, title_id, encrypted_reason).await?;
    let event = AuditEvent {
        firm_id,
        user_id: audit_user_id,
        action: "finance.title.cancelled",
        subject_type: "FinanceTitle",
        subject_id: Some(title_id),
        subject_key: None,
        metadata: json!({"kind":kind}),
    };
    audit_tx(tx, event).await
}

/// Only titles without active settlements, and not yet cancelled, can be cancelled.
async fn ensure_no_active_settlements_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    status: &str,
) -> laravel::Result<()> {
    let active = tx.query("SELECT EXISTS(SELECT 1 FROM finance_title_settlements WHERE firm_id=$1 AND title_id=$2 AND reversed_by_entry_id IS NULL)")
        .bind(firm_id).bind(title_id).scalar::<bool>().await?.unwrap_or(false);
    if active || status == "cancelado" {
        return Err(invalid_field(
            "reason",
            "Só é possível cancelar títulos sem baixas ativas.",
        ));
    }
    Ok(())
}

/// Cancelling takes the title out of its month. Titles of clients' money are in no month of the books.
async fn ensure_title_month_open_tx(tx: &mut Transaction<'_>, firm_id: i64, title_id: i64) -> laravel::Result<()> {
    let month = tx
        .query(
            "SELECT t.competence_month::text FROM finance_titles t
             JOIN finance_categories c ON c.firm_id=t.firm_id AND c.id=t.category_id
             WHERE t.firm_id=$1 AND t.id=$2 AND c.nature<>'passivo_terceiros'",
        )
        .bind(firm_id)
        .bind(title_id)
        .scalar::<String>()
        .await?;
    let Some(month) = month else { return Ok(()) };
    if is_closed_tx(tx, firm_id, &month).await? {
        return Err(closed_month_error(
            "reason",
            &month,
            "Registre a correção em um mês aberto",
        ));
    }
    Ok(())
}

/// Fee-event titles are cancelled with their event, unless that cancellation is the caller.
async fn ensure_not_fee_linked_tx(tx: &mut Transaction<'_>, firm_id: i64, title_id: i64) -> laravel::Result<()> {
    let fee_linked = tx
        .query("SELECT EXISTS(SELECT 1 FROM case_fee_event_titles WHERE firm_id=$1 AND finance_title_id=$2)")
        .bind(firm_id)
        .bind(title_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    let fee_event_cancel_in_progress = tx
        .query("SELECT COALESCE(current_setting('actaz.case_fee_title_cancel',true),'')='on'")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if fee_linked && !fee_event_cancel_in_progress {
        return Err(invalid_field("reason", "Use o cancelamento do evento de honorários"));
    }
    Ok(())
}

/// Invoice titles are cancelled with their invoice, unless that cancellation is the caller.
async fn ensure_not_invoice_linked_tx(tx: &mut Transaction<'_>, firm_id: i64, title_id: i64) -> laravel::Result<()> {
    let invoice_linked = tx
        .query("SELECT EXISTS(SELECT 1 FROM invoices WHERE firm_id=$1 AND (receivable_title_id=$2 OR expense_receivable_title_id=$2))")
        .bind(firm_id)
        .bind(title_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    let invoice_cancel_in_progress = tx
        .query("SELECT COALESCE(current_setting('actaz.invoice_cancel',true),'')='on'")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if invoice_linked && !invoice_cancel_in_progress {
        return Err(invalid_field(
            "reason",
            "Título vinculado à fatura; cancele pela fatura.",
        ));
    }
    Ok(())
}

/// Marks the title cancelled and stops its reminders, expense lifecycle and provider charges.
async fn mark_cancelled_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    encrypted_reason: &str,
) -> laravel::Result<()> {
    tx.query("SELECT set_config('actaz.finance_title_status','on',true)")
        .statement()
        .await?;
    tx.query(
        "UPDATE finance_titles SET status='cancelado',cancellation_reason_encrypted=$1 WHERE firm_id=$2 AND id=$3",
    )
    .bind(encrypted_reason)
    .bind(firm_id)
    .bind(title_id)
    .update()
    .await?;
    crate::services::finance_collection::cancel_title_outbox_tx(tx, firm_id, title_id, "titulo_cancelado").await?;
    tx.query("UPDATE collection_reminders SET active=false WHERE firm_id=$1 AND title_id=$2 AND active=true")
        .bind(firm_id)
        .bind(title_id)
        .update()
        .await?;
    crate::services::case_expenses::sync_title_lifecycle_tx(tx, firm_id, title_id).await?;
    crate::services::payments::cancel_title_charges_tx(tx, firm_id, title_id).await
}

pub async fn undo_title_settlement(
    firm_id: i64,
    settlement_id: i64,
    created_by: i64,
    audit_user_id: i64,
    reversed_on: &str,
) -> laravel::Result<i64> {
    db::transaction(async |tx| {
        undo_title_settlement_tx(tx, firm_id, settlement_id, created_by, audit_user_id, reversed_on).await
    })
    .await
}

/// The settlement being undone, with the entry it posted.
struct Snapshot {
    title_id: i64,
    entry_id: i64,
    category_id: i64,
    kind: String,
    account_id: i64,
    amount_cents: i64,
    direction: String,
}

pub(crate) async fn undo_title_settlement_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    settlement_id: i64,
    created_by: i64,
    audit_user_id: i64,
    reversed_on: &str,
) -> laravel::Result<i64> {
    let encrypted = crypt::encrypt_string("Estorno de baixa")?;
    let now = laravel::now().timestamp();
    lock_firm_update_tx(tx, firm_id).await?;
    ensure_open_tx(tx, firm_id, "reversed_on", reversed_on).await?;
    let snapshot = settlement_snapshot_tx(tx, firm_id, settlement_id).await?;
    ensure_undoable_tx(tx, firm_id, settlement_id).await?;
    lock_undo_rows_tx(tx, firm_id, settlement_id, &snapshot).await?;
    let reversal_id = insert_undo_entry_tx(tx, firm_id, &snapshot, (&encrypted, created_by, reversed_on)).await?;
    copy_entry_link_tx(tx, firm_id, snapshot.entry_id, reversal_id).await?;
    mark_settlement_reversed_tx(tx, firm_id, settlement_id, reversal_id).await?;
    reactivate_reminders_tx(tx, firm_id, snapshot.title_id, now).await?;
    crate::services::case_expenses::sync_title_lifecycle_tx(tx, firm_id, snapshot.title_id).await?;
    crate::services::case_fees::sync_event_after_title_reversal_tx(
        tx,
        firm_id,
        snapshot.title_id,
        reversed_on,
        created_by,
        audit_user_id,
    )
    .await?;
    let event = AuditEvent {
        firm_id,
        user_id: audit_user_id,
        action: "finance.title.settlement_reversed",
        subject_type: "FinanceTitle",
        subject_id: Some(snapshot.title_id),
        subject_key: None,
        metadata: json!({"kind":snapshot.kind,"settlement_id":settlement_id,"reversal_entry_id":reversal_id}),
    };
    audit_tx(tx, event).await?;
    Ok(reversal_id)
}

async fn mark_settlement_reversed_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    settlement_id: i64,
    reversal_id: i64,
) -> laravel::Result<()> {
    tx.query("UPDATE finance_title_settlements SET reversed_by_entry_id=$1 WHERE firm_id=$2 AND id=$3")
        .bind(reversal_id)
        .bind(firm_id)
        .bind(settlement_id)
        .update()
        .await?;
    Ok(())
}

async fn settlement_snapshot_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    settlement_id: i64,
) -> laravel::Result<Snapshot> {
    let row = tx
        .query(
            "SELECT s.title_id,s.entry_id,t.category_id,t.kind,e.account_id,e.amount_cents,e.direction
            FROM finance_title_settlements s JOIN finance_titles t ON t.firm_id=s.firm_id AND t.id=s.title_id
            JOIN finance_entries e ON e.firm_id=s.firm_id AND e.id=s.entry_id
            WHERE s.firm_id=$1 AND s.id=$2",
        )
        .bind(firm_id)
        .bind(settlement_id)
        .select_one_as::<(i64, i64, i64, String, i64, i64, String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let (title_id, entry_id, category_id, kind, account_id, amount_cents, direction) = row;
    Ok(Snapshot {
        title_id,
        entry_id,
        category_id,
        kind,
        account_id,
        amount_cents,
        direction,
    })
}

/// Provider receipts and client-fund statement settlements are undone through their own flows.
async fn ensure_undoable_tx(tx: &mut Transaction<'_>, firm_id: i64, settlement_id: i64) -> laravel::Result<()> {
    let provider_settled = tx
        .query(
            "SELECT EXISTS(
            SELECT 1 FROM finance_charge_settlements cs
            JOIN finance_title_settlements s ON s.firm_id=cs.firm_id AND s.entry_id=cs.entry_id
            WHERE s.firm_id=$1 AND s.id=$2 AND cs.kind='receipt')",
        )
        .bind(firm_id)
        .bind(settlement_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if provider_settled {
        return Err(invalid_field(
            "settlement_id",
            "Baixas recebidas por provedor devem ser tratadas pela conciliação da cobrança.",
        ));
    }
    let is_active_client_fund_statement_settlement = tx.query("SELECT EXISTS(
            SELECT 1 FROM client_fund_statement_fee_settlements f
            JOIN client_fund_statements s ON s.firm_id=f.firm_id AND s.id=f.statement_id
            WHERE f.firm_id=$1 AND f.settlement_id=$2
              AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals r WHERE r.firm_id=s.firm_id AND r.statement_id=s.id)
            UNION ALL
            SELECT 1 FROM client_fund_statement_expenses e
            JOIN client_fund_statements s ON s.firm_id=e.firm_id AND s.id=e.statement_id
            JOIN finance_title_settlements ts ON ts.firm_id=e.firm_id AND ts.entry_id=e.entry_id
            WHERE e.firm_id=$1 AND ts.id=$2
              AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals r WHERE r.firm_id=s.firm_id AND r.statement_id=s.id))")
            .bind(firm_id).bind(settlement_id).scalar::<bool>().await?.unwrap_or(false);
    if is_active_client_fund_statement_settlement {
        return Err(invalid_field(
            "settlement_id",
            "Estorne primeiro a prestação de contas que produziu esta baixa.",
        ));
    }
    Ok(())
}

/// Locks category, account, entry, title and settlement; the entry must not be reversed yet.
async fn lock_undo_rows_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    settlement_id: i64,
    snapshot: &Snapshot,
) -> laravel::Result<()> {
    tx.query("SELECT id FROM finance_categories WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(snapshot.category_id)
        .select_as::<(i64,)>()
        .await?;
    tx.query("SELECT id FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(snapshot.account_id)
        .select_as::<(i64,)>()
        .await?;
    tx.query("SELECT id FROM finance_entries WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(snapshot.entry_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    tx.query("SELECT id FROM finance_titles WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(snapshot.title_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    tx.query("SELECT id FROM finance_title_settlements WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(settlement_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    ensure_entry_not_reversed_tx(tx, firm_id, snapshot.entry_id).await
}

async fn ensure_entry_not_reversed_tx(tx: &mut Transaction<'_>, firm_id: i64, entry_id: i64) -> laravel::Result<()> {
    let reversed = tx
        .query("SELECT EXISTS(SELECT 1 FROM finance_entries WHERE firm_id=$1 AND reverses_entry_id=$2)")
        .bind(firm_id)
        .bind(entry_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if reversed {
        return Err(invalid_field("settlement_id", "Esta baixa já foi estornada."));
    }
    Ok(())
}

/// Posts the opposite entry; the undo flag lets the database accept the reversal of a settlement entry.
async fn insert_undo_entry_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    snapshot: &Snapshot,
    (encrypted, created_by, reversed_on): (&str, i64, &str),
) -> laravel::Result<i64> {
    let reverse_direction = if snapshot.direction == "entrada" {
        "saida"
    } else {
        "entrada"
    };
    tx.query("SET LOCAL actaz.finance_title_settlement_undo = 'on'")
        .statement()
        .await?;
    let reversal_id=tx.query("INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by,reverses_entry_id,reversal_reason_encrypted,corrects_month)
            VALUES($1,$2,$3,$4,$5,$6::date,date_trunc('month',$6::date)::date,$7,$8,$9,$10,closed_month_of_entry($1,$9)) RETURNING id")
            .bind(firm_id).bind(snapshot.account_id).bind(snapshot.category_id).bind(snapshot.amount_cents).bind(reverse_direction).bind(reversed_on)
            .bind(encrypted).bind(created_by).bind(snapshot.entry_id).bind(encrypted).insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
    tx.query("SET LOCAL actaz.finance_title_settlement_undo = 'off'")
        .statement()
        .await?;
    Ok(reversal_id)
}

/// The reversal entry keeps the original's contact and case link.
async fn copy_entry_link_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    entry_id: i64,
    reversal_id: i64,
) -> laravel::Result<()> {
    let link = tx
        .query("SELECT contact_id,legal_case_id FROM finance_entry_links WHERE firm_id=$1 AND entry_id=$2")
        .bind(firm_id)
        .bind(entry_id)
        .select_one_as::<(Option<i64>, Option<i64>)>()
        .await?;
    let Some((contact_id, legal_case_id)) = link else {
        return Ok(());
    };
    tx.query("INSERT INTO finance_entry_links(firm_id,entry_id,contact_id,legal_case_id) VALUES($1,$2,$3,$4)")
        .bind(firm_id)
        .bind(reversal_id)
        .bind(contact_id)
        .bind(legal_case_id)
        .insert()
        .await?;
    Ok(())
}

/// Reminders still in the future for a title that is open again are scheduled again.
async fn reactivate_reminders_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    now: laravel::time::Timestamp,
) -> laravel::Result<()> {
    tx.query("UPDATE collection_reminders r SET active=true,status=CASE WHEN EXISTS (
                SELECT 1 FROM finance_title_links l JOIN contacts c ON c.firm_id=l.firm_id AND c.id=l.contact_id
                WHERE l.firm_id=r.firm_id AND l.title_id=r.title_id AND c.contact_type='client'
                    AND ((r.channel='email' AND c.email IS NOT NULL) OR (r.channel='whatsapp' AND c.phone IS NOT NULL))
            ) THEN 'agendada' ELSE 'sem_destinatario' END
            FROM finance_titles t WHERE r.firm_id=$1 AND r.title_id=$2 AND r.active=false
                AND r.scheduled_at > $3 AND t.firm_id=r.firm_id AND t.id=r.title_id AND t.status IN ('aberto','parcial')
                AND NOT EXISTS (SELECT 1 FROM collection_outbox o WHERE o.firm_id=r.firm_id AND o.reminder_id=r.id AND o.status='enviado')")
            .bind(firm_id).bind(title_id).bind(now).update().await?;
    Ok(())
}

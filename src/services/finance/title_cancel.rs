use laravel::crypt::{self};
use laravel::db::{self, Transaction};
use laravel::validation::InvalidInput;
use serde_json::json;

use super::*;

pub async fn cancel_title(firm_id: i64, title_id: i64, reason: &str, audit_user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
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
    let row = tx
        .query("SELECT kind,status FROM finance_titles WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(title_id)
        .select_one_as::<(String, String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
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
        let mut errors = InvalidInput::new();
        errors.add("reason", "Use o cancelamento do evento de honorários");
        return Err(errors.into());
    }
    if reason.trim().is_empty() || reason.chars().count() > 160 {
        let mut errors = InvalidInput::new();
        errors.add("reason", "Informe o motivo do cancelamento (até 160 caracteres).");
        return Err(errors.into());
    }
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
        let mut errors = InvalidInput::new();
        errors.add("reason", "Título vinculado à fatura; cancele pela fatura.");
        return Err(errors.into());
    }
    let active = tx.query("SELECT EXISTS(SELECT 1 FROM finance_title_settlements WHERE firm_id=$1 AND title_id=$2 AND reversed_by_entry_id IS NULL)")
        .bind(firm_id).bind(title_id).scalar::<bool>().await?.unwrap_or(false);
    if active || row.1 == "cancelado" {
        let mut errors = InvalidInput::new();
        errors.add("reason", "Só é possível cancelar títulos sem baixas ativas.");
        return Err(errors.into());
    }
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
    tx.query("UPDATE collection_outbox SET status='cancelado' WHERE firm_id=$1 AND title_id=$2 AND status='pendente'")
        .bind(firm_id)
        .bind(title_id)
        .update()
        .await?;
    tx.query("UPDATE collection_reminders SET active=false WHERE firm_id=$1 AND title_id=$2 AND active=true")
        .bind(firm_id)
        .bind(title_id)
        .update()
        .await?;
    crate::services::case_expenses::sync_title_lifecycle_tx(tx, firm_id, title_id).await?;
    crate::services::payments::cancel_title_charges_tx(tx, firm_id, title_id).await?;
    audit_tx(
        tx,
        AuditEvent {
            firm_id,
            user_id: audit_user_id,
            action: "finance.title.cancelled",
            subject_type: "FinanceTitle",
            subject_id: Some(title_id),
            subject_key: None,
            metadata: json!({"kind":row.0}),
        },
    )
    .await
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
    tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    let snapshot = tx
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
        let mut errors = InvalidInput::new();
        errors.add(
            "settlement_id",
            "Baixas recebidas por provedor devem ser tratadas pela conciliação da cobrança.",
        );
        return Err(errors.into());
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
        let mut errors = InvalidInput::new();
        errors.add(
            "settlement_id",
            "Estorne primeiro a prestação de contas que produziu esta baixa.",
        );
        return Err(errors.into());
    }
    tx.query("SELECT id FROM finance_categories WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(snapshot.2)
        .select_as::<(i64,)>()
        .await?;
    tx.query("SELECT id FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(snapshot.4)
        .select_as::<(i64,)>()
        .await?;
    tx.query("SELECT id FROM finance_entries WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(snapshot.1)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    tx.query("SELECT id FROM finance_titles WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(snapshot.0)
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
    if tx
        .query("SELECT EXISTS(SELECT 1 FROM finance_entries WHERE firm_id=$1 AND reverses_entry_id=$2)")
        .bind(firm_id)
        .bind(snapshot.1)
        .scalar::<bool>()
        .await?
        .unwrap_or(false)
    {
        let mut errors = InvalidInput::new();
        errors.add("settlement_id", "Esta baixa já foi estornada.");
        return Err(errors.into());
    }
    let reverse_direction = if snapshot.6 == "entrada" { "saida" } else { "entrada" };
    tx.query("SET LOCAL actaz.finance_title_settlement_undo = 'on'")
        .statement()
        .await?;
    let reversal_id=tx.query("INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by,reverses_entry_id,reversal_reason_encrypted)
            VALUES($1,$2,$3,$4,$5,$6::date,date_trunc('month',$6::date)::date,$7,$8,$9,$10) RETURNING id")
            .bind(firm_id).bind(snapshot.4).bind(snapshot.2).bind(snapshot.5).bind(reverse_direction).bind(reversed_on)
            .bind(&encrypted).bind(created_by).bind(snapshot.1).bind(&encrypted).insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
    tx.query("SET LOCAL actaz.finance_title_settlement_undo = 'off'")
        .statement()
        .await?;
    if let Some((contact_id, legal_case_id)) = tx
        .query("SELECT contact_id,legal_case_id FROM finance_entry_links WHERE firm_id=$1 AND entry_id=$2")
        .bind(firm_id)
        .bind(snapshot.1)
        .select_one_as::<(Option<i64>, Option<i64>)>()
        .await?
    {
        tx.query("INSERT INTO finance_entry_links(firm_id,entry_id,contact_id,legal_case_id) VALUES($1,$2,$3,$4)")
            .bind(firm_id)
            .bind(reversal_id)
            .bind(contact_id)
            .bind(legal_case_id)
            .insert()
            .await?;
    }
    tx.query("UPDATE finance_title_settlements SET reversed_by_entry_id=$1 WHERE firm_id=$2 AND id=$3")
        .bind(reversal_id)
        .bind(firm_id)
        .bind(settlement_id)
        .update()
        .await?;
    tx.query("UPDATE collection_reminders r SET active=true,status=CASE WHEN EXISTS (
                SELECT 1 FROM finance_title_links l JOIN contacts c ON c.firm_id=l.firm_id AND c.id=l.contact_id
                WHERE l.firm_id=r.firm_id AND l.title_id=r.title_id AND c.contact_type='client'
                    AND ((r.channel='email' AND c.email IS NOT NULL) OR (r.channel='whatsapp' AND c.phone IS NOT NULL))
            ) THEN 'agendada' ELSE 'sem_destinatario' END
            FROM finance_titles t WHERE r.firm_id=$1 AND r.title_id=$2 AND r.active=false
                AND r.scheduled_at > $3 AND t.firm_id=r.firm_id AND t.id=r.title_id AND t.status IN ('aberto','parcial')
                AND NOT EXISTS (SELECT 1 FROM collection_outbox o WHERE o.firm_id=r.firm_id AND o.reminder_id=r.id AND o.status='enviado')")
            .bind(firm_id).bind(snapshot.0).bind(now).update().await?;
    crate::services::case_expenses::sync_title_lifecycle_tx(tx, firm_id, snapshot.0).await?;
    crate::services::case_fees::sync_event_after_title_reversal_tx(
        tx,
        firm_id,
        snapshot.0,
        reversed_on,
        created_by,
        audit_user_id,
    )
    .await?;
    audit_tx(
        tx,
        AuditEvent {
            firm_id,
            user_id: audit_user_id,
            action: "finance.title.settlement_reversed",
            subject_type: "FinanceTitle",
            subject_id: Some(snapshot.0),
            subject_key: None,
            metadata: json!({"kind":snapshot.3,"settlement_id":settlement_id,"reversal_entry_id":reversal_id}),
        },
    )
    .await?;
    Ok(reversal_id)
}

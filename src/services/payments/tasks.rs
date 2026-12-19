use laravel::db::{self, Transaction};
use serde_json::json;

use super::{audit, finish_inbox_tx, lock_firm_share_tx, require_webhook_claim_tx, transition_charge_status_tx};

/// The manual-review task a payment event opens, identified by (firm, charge, kind).
#[derive(Clone, Copy)]
struct PaymentTask<'a> {
    connection_id: i64,
    charge_id: i64,
    provider_payment_id: &'a str,
    kind: &'a str,
    actor_id: i64,
    title: &'a str,
    description: &'a str,
}

pub(super) async fn create_refund_review_task(
    firm_id: i64,
    connection_id: i64,
    charge_id: i64,
    inbox_id: i64,
    claim_token: &str,
    provider_payment_id: &str,
    event_kind: &str,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_firm_share_tx(tx, firm_id).await?;
        require_webhook_claim_tx(tx, inbox_id, claim_token).await?;
        let user_id = payment_task_actor(tx, firm_id, connection_id).await?;
        let task = PaymentTask {
            connection_id,
            charge_id,
            provider_payment_id,
            kind: event_kind,
            actor_id: user_id,
            title: "Revisar estorno de cobrança recebida",
            description: "Estorno, estorno parcial ou contestação do provedor: revisar manualmente a baixa financeira.",
        };
        create_idempotent_payment_task(tx, firm_id, &task).await?;
        transition_charge_status_tx(tx, firm_id, charge_id, "refundado", None, None).await?;
        audit(
            tx,
            firm_id,
            user_id,
            "finance.charge.refund_received",
            "FinanceCharge",
            charge_id,
            json!({"kind": "refund"}),
        )
        .await?;
        finish_inbox_tx(tx, inbox_id, claim_token, "processado", charge_id).await
    })
    .await
}

async fn payment_task_actor(tx: &mut Transaction<'_>, firm_id: i64, connection_id: i64) -> laravel::Result<i64> {
    tx.query("SELECT fu.user_id FROM payment_provider_connections p JOIN firm_user fu ON fu.firm_id=p.firm_id AND fu.id=p.created_by WHERE p.firm_id=$1 AND p.id=$2")
        .bind(firm_id).bind(connection_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))
}

async fn create_idempotent_payment_task(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    task: &PaymentTask<'_>,
) -> laravel::Result<()> {
    let PaymentTask {
        connection_id,
        charge_id,
        provider_payment_id,
        kind,
        actor_id,
        title,
        description,
    } = *task;
    let provider = tx
        .query("SELECT provider FROM payment_provider_connections WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(connection_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let task_id = tx.query("INSERT INTO tasks(firm_id,area,title,description,status,priority,created_by_id,created_at,updated_at) VALUES($1,'adm',$2,$3,'todo','high',$4,now(),now()) RETURNING id")
        .bind(firm_id).bind(title).bind(description).bind(actor_id).insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
    let linked_task = tx.query("INSERT INTO payment_event_tasks(firm_id,provider,provider_payment_id,task_kind,task_id,charge_id) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(firm_id,charge_id,task_kind) DO NOTHING RETURNING task_id")
        .bind(firm_id).bind(provider.as_str()).bind(provider_payment_id).bind(kind).bind(task_id).bind(charge_id).select_one_as::<(i64,)>().await?;
    if linked_task.is_none() {
        tx.query("DELETE FROM tasks WHERE firm_id=$1 AND id=$2")
            .bind(firm_id)
            .bind(task_id)
            .delete()
            .await?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn create_reconciliation_task_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    connection_id: i64,
    charge_id: i64,
    inbox_id: i64,
    claim_token: &str,
    provider_payment_id: &str,
    provider: &str,
    event_kind: &str,
    late_after_cancellation: bool,
) -> laravel::Result<()> {
    require_webhook_claim_tx(tx, inbox_id, claim_token).await?;
    let actor_id = payment_task_actor(tx, firm_id, connection_id).await?;
    let task = PaymentTask {
        connection_id,
        charge_id,
        provider_payment_id,
        kind: event_kind,
        actor_id,
        title: "Pagamento recebido sem título em aberto — conciliar",
        description: "O provedor informou um recebimento sem título em aberto. Concilie manualmente; nenhum lançamento foi criado.",
    };
    create_idempotent_payment_task(tx, firm_id, &task).await?;
    let status = if late_after_cancellation {
        "pago_apos_cancelamento"
    } else {
        "requer_conciliacao"
    };
    transition_charge_status_tx(tx, firm_id, charge_id, status, None, None).await?;
    finish_inbox_tx(tx, inbox_id, claim_token, "requer_conciliacao", charge_id).await?;
    let metadata = json!({"kind": "received_without_open_title", "provider": provider});
    let action = "finance.charge.reconciliation_required";
    audit(tx, firm_id, actor_id, action, "FinanceCharge", charge_id, metadata).await
}

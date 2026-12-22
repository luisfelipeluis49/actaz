//! Transaction-safe cancellation hooks for `collection_outbox` and linked `mail_outbox` rows (#437).

use laravel::db::{self, Transaction};
use laravel::time::Timestamp;

/// Cancels in-flight `collection_outbox` rows for a title and any pending `mail_outbox` rows they created.
pub async fn cancel_title_outbox_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    reason: &str,
) -> laravel::Result<u64> {
    let now = laravel::now().timestamp();
    let mail_ids = tx
        .query(
            "UPDATE collection_outbox
             SET status = 'cancelado',
                 failure_reason = $3,
                 claimed_at = NULL,
                 claim_token = NULL,
                 updated_at = $4
             WHERE firm_id = $1 AND title_id = $2
               AND (status IN ('pendente', 'enfileirado') OR (status = 'processando' AND dispatched_at IS NULL))
             RETURNING mail_outbox_id",
        )
        .bind(firm_id)
        .bind(title_id)
        .bind(reason)
        .bind(now)
        .select_as::<(Option<i64>,)>()
        .await?;
    let count = mail_ids.len() as u64;
    cancel_linked_mail_ids_tx(tx, firm_id, mail_ids, now).await?;
    Ok(count)
}

/// Cancels in-flight `collection_outbox` rows for a merged source contact and linked pending `mail_outbox` rows.
pub async fn cancel_contact_outbox_on_merge_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    source_contact_id: i64,
) -> laravel::Result<u64> {
    let now = laravel::now().timestamp();
    let mail_ids = tx
        .query(
            "UPDATE collection_outbox
             SET status = 'cancelado',
                 failure_reason = 'contato_mesclado',
                 claimed_at = NULL,
                 claim_token = NULL,
                 updated_at = $3
             WHERE firm_id = $1 AND contact_id = $2
               AND (status IN ('pendente', 'enfileirado') OR (status = 'processando' AND dispatched_at IS NULL))
             RETURNING mail_outbox_id",
        )
        .bind(firm_id)
        .bind(source_contact_id)
        .bind(now)
        .select_as::<(Option<i64>,)>()
        .await?;
    let count = mail_ids.len() as u64;
    cancel_linked_mail_ids_tx(tx, firm_id, mail_ids, now).await?;
    Ok(count)
}

/// Cancels in-flight `collection_outbox` rows FIRST, then deletes linked `mail_outbox` rows,
/// matching the lock order (`collection_outbox` -> `mail_outbox`) of the mail delivery gate
/// so no address remains queued and concurrent erasure cannot deadlock with delivery.
pub async fn cancel_contact_outbox_on_erasure(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    db::query!(
        "UPDATE collection_outbox
         SET status = 'cancelado',
             failure_reason = 'contato_removido',
             claimed_at = NULL,
             claim_token = NULL,
             updated_at = {now}
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}
           AND (status IN ('pendente', 'enfileirado') OR (status = 'processando' AND dispatched_at IS NULL))"
    )
    .update()
    .await?;
    db::query!(
        "SELECT id FROM collection_outbox
         WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND mail_outbox_id IS NOT NULL
         ORDER BY id FOR UPDATE"
    )
    .select_as::<(i64,)>()
    .await?;
    db::query!(
        "DELETE FROM mail_outbox
         WHERE firm_id = {firm_id}
           AND id IN (
               SELECT mail_outbox_id FROM collection_outbox
               WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND mail_outbox_id IS NOT NULL
           )"
    )
    .delete()
    .await?;
    Ok(())
}

/// Cancels pending/enfileirado `collection_outbox` rows for titles already settled or cancelled, plus linked mail.
pub async fn cancel_closed_titles_outbox() -> laravel::Result<u64> {
    let now = laravel::now().timestamp();
    db::transaction(async |tx| {
        let rows = tx
            .query(
                "UPDATE collection_outbox o
                 SET status = 'cancelado',
                     failure_reason = CASE WHEN t.status = 'quitado' THEN 'titulo_quitado' ELSE 'titulo_cancelado' END,
                     claimed_at = NULL,
                     claim_token = NULL,
                     updated_at = $1
                 FROM finance_titles t
                 WHERE o.firm_id = t.firm_id AND o.title_id = t.id
                   AND t.status IN ('quitado', 'cancelado')
                   AND (o.status IN ('pendente', 'enfileirado')
                        OR (o.status = 'processando' AND o.dispatched_at IS NULL))
                 RETURNING o.firm_id, o.mail_outbox_id",
            )
            .bind(now)
            .select_as::<(i64, Option<i64>)>()
            .await?;
        let count = rows.len() as u64;
        for (firm_id, mail_id) in rows {
            if let Some(id) = mail_id {
                cancel_single_mail_tx(tx, firm_id, id, now).await?;
            }
        }
        Ok(count)
    })
    .await
}

async fn cancel_linked_mail_ids_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    mail_ids: Vec<(Option<i64>,)>,
    now: Timestamp,
) -> laravel::Result<()> {
    for (mail_id,) in mail_ids {
        if let Some(id) = mail_id {
            cancel_single_mail_tx(tx, firm_id, id, now).await?;
        }
    }
    Ok(())
}

pub(super) async fn cancel_single_mail_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    mail_outbox_id: i64,
    now: Timestamp,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE mail_outbox
         SET status = 'cancelled', claim_token = NULL, updated_at = $3
         WHERE firm_id = $1 AND id = $2 AND status = 'pending'",
    )
    .bind(firm_id)
    .bind(mail_outbox_id)
    .bind(now)
    .update()
    .await?;
    Ok(())
}

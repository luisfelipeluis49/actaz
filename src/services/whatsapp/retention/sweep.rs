use laravel::db;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SweepWhatsappResult {
    pub webhook_events_deleted: u64,
    pub messages_deleted: u64,
    pub threads_deleted: u64,
    pub rate_caps_deleted: u64,
}

/// Daily retention sweep for WhatsApp data (LGPD Art. 15/16):
/// - processed webhook events older than 30 days
/// - messages and inactive threads older than 24 months (default interaction retention)
/// - hourly turn-cap buckets older than 24 hours
pub async fn sweep_expired() -> laravel::Result<SweepWhatsappResult> {
    let result = SweepWhatsappResult {
        webhook_events_deleted: delete_processed_webhook_events().await?,
        messages_deleted: delete_old_messages().await?,
        threads_deleted: delete_inactive_threads().await?,
        rate_caps_deleted: delete_old_rate_caps().await?,
    };
    tracing::info!(
        webhook_events_deleted = result.webhook_events_deleted,
        messages_deleted = result.messages_deleted,
        threads_deleted = result.threads_deleted,
        rate_caps_deleted = result.rate_caps_deleted,
        "whatsapp retention sweep completed"
    );
    Ok(result)
}

async fn delete_processed_webhook_events() -> laravel::Result<u64> {
    db::query!(
        "DELETE FROM whatsapp_webhook_events
         WHERE status = 'processed'
           AND COALESCE(processed_at, updated_at) < now() - INTERVAL '30 days'"
    )
    .delete()
    .await
}

async fn delete_old_messages() -> laravel::Result<u64> {
    db::query!(
        "DELETE FROM whatsapp_messages
         WHERE event_timestamp < now() - INTERVAL '24 months'"
    )
    .delete()
    .await
}

async fn delete_inactive_threads() -> laravel::Result<u64> {
    db::query!(
        "DELETE FROM whatsapp_threads t
         WHERE COALESCE(t.last_message_at, t.updated_at) < now() - INTERVAL '24 months'
           AND NOT EXISTS (
               SELECT 1 FROM whatsapp_messages m
               WHERE m.firm_id = t.firm_id AND m.thread_id = t.id
           )"
    )
    .delete()
    .await
}

async fn delete_old_rate_caps() -> laravel::Result<u64> {
    db::query!(
        "DELETE FROM whatsapp_hourly_turn_caps
         WHERE bucket_start < now() - INTERVAL '24 hours'"
    )
    .delete()
    .await
}

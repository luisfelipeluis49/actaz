use laravel::db::Transaction;

/// What Meta answered about a saved WhatsApp connection (ADR 0057).
///
/// The data are now saved even when Meta refuses them, so a row may name a number that its firm has not shown to be
/// its own. Only `number_verified_at` says that: webhooks are routed to verified rows, and the number is unique among
/// them only. Rows that are `connected` today were saved after Meta had answered for their number, so they count as
/// verified.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for statement in [
        "ALTER TABLE whatsapp_connections
         ADD COLUMN number_verified_at TIMESTAMPTZ,
         ADD COLUMN subscribed_at TIMESTAMPTZ,
         ADD COLUMN checked_at TIMESTAMPTZ,
         ADD COLUMN unreadable_message_at TIMESTAMPTZ,
         ADD COLUMN verified_name VARCHAR(255),
         ADD COLUMN meta_display_phone VARCHAR(64),
         ADD COLUMN app_name VARCHAR(255)",
        "UPDATE whatsapp_connections SET number_verified_at = COALESCE(configured_at, updated_at)
         WHERE status = 'connected'",
        "ALTER TABLE whatsapp_connections DROP CONSTRAINT whatsapp_connections_phone_number_id_unique",
        "CREATE UNIQUE INDEX whatsapp_connections_verified_number_unique
         ON whatsapp_connections (phone_number_id) WHERE number_verified_at IS NOT NULL",
        "CREATE INDEX whatsapp_connections_phone_number_id_index ON whatsapp_connections (phone_number_id)",
    ] {
        tx.query(statement).statement().await?;
    }
    Ok(())
}

use laravel::db::Transaction;

/// When the conversation window got its one fixed answer (#519, ADR 0060). `NULL` means it has none yet.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE whatsapp_threads ADD COLUMN IF NOT EXISTS auto_reply_sent_at TIMESTAMPTZ")
        .statement()
        .await?;
    Ok(())
}

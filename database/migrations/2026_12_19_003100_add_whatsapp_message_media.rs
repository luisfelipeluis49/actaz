use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE whatsapp_messages
         ADD COLUMN vault_document_id BIGINT NULL,
         ADD COLUMN media_mime_type VARCHAR(120) NULL,
         ADD COLUMN media_status VARCHAR(32) NULL,
         ADD CONSTRAINT whatsapp_messages_vault_document_firm_fk
             FOREIGN KEY (firm_id, vault_document_id)
             REFERENCES vault_documents(firm_id, id)
             ON DELETE SET NULL (vault_document_id),
         ADD CONSTRAINT whatsapp_messages_media_status_check
             CHECK (media_status IS NULL OR media_status IN ('stored', 'rejected', 'failed'))",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX whatsapp_messages_vault_document_idx
         ON whatsapp_messages (firm_id, vault_document_id)
         WHERE vault_document_id IS NOT NULL",
    )
    .statement()
    .await?;

    Ok(())
}

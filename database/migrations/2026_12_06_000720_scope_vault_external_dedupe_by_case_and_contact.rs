use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("DROP INDEX IF EXISTS vault_documents_external_source_etag_unique")
        .statement()
        .await?;
    tx.query(
        "CREATE UNIQUE INDEX vault_documents_external_source_etag_unique
            ON vault_documents (
                firm_id,
                external_connector,
                external_drive_id,
                external_item_id,
                external_etag,
                COALESCE(legal_case_id, 0),
                COALESCE(contact_id, 0)
            )
            WHERE deleted_at IS NULL AND external_connector IS NOT NULL",
    )
    .statement()
    .await?;
    Ok(())
}

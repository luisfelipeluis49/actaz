use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE filing_packages
            ADD COLUMN secondary_protocol_encrypted TEXT,
            ADD COLUMN court_check_reason_encrypted TEXT",
    )
    .statement()
    .await?;
    Ok(())
}

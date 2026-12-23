use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE filing_packages
            ADD COLUMN protocol_unconfirmed BOOLEAN NOT NULL DEFAULT FALSE",
    )
    .statement()
    .await?;
    Ok(())
}

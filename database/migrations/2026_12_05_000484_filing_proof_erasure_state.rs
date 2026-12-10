use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE filing_proofs ADD COLUMN erased_at TIMESTAMPTZ")
        .statement()
        .await?;
    Ok(())
}

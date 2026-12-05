use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE filing_proofs ADD COLUMN erased_at TIMESTAMPTZ")
        .statement()
        .await?;
    Ok(())
}

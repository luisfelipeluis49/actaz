use laravel::db::Transaction;

/// A rotation that could not read every value is recorded as incomplete (#519, ADR 0014).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE firm_security_policies ADD COLUMN last_key_rotation_skipped BIGINT NOT NULL DEFAULT 0")
        .statement()
        .await?;
    Ok(())
}

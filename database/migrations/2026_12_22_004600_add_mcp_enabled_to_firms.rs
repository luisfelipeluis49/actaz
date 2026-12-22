use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE firms
            ADD COLUMN mcp_enabled BOOLEAN NOT NULL DEFAULT FALSE,
            ADD COLUMN mcp_enabled_at TIMESTAMPTZ NULL,
            ADD COLUMN mcp_enabled_by BIGINT NULL REFERENCES users(id) ON DELETE SET NULL",
    )
    .statement()
    .await?;
    Ok(())
}

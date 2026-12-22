use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE filing_packages
            ADD COLUMN handoff_requires_court_check BOOLEAN NOT NULL DEFAULT FALSE,
            ADD COLUMN court_checked_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            ADD COLUMN court_checked_at TIMESTAMPTZ NULL",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX filing_packages_submitting_idx
         ON filing_packages (updated_at)
         WHERE status = 'submitting'",
    )
    .statement()
    .await?;
    Ok(())
}

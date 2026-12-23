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
        "UPDATE filing_packages fp
         SET handoff_requires_court_check = TRUE
         WHERE fp.status <> 'filed'
           AND (
             fp.status = 'handoff_required'
             OR EXISTS (
                 SELECT 1 FROM filing_attempts fa
                 WHERE fa.firm_id = fp.firm_id
                   AND fa.filing_package_id = fp.id
                   AND fa.status = 'handoff_required'
             )
           )",
    )
    .update()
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

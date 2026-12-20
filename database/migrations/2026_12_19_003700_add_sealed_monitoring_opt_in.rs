use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE legal_cases
         ADD COLUMN sealed_monitoring_opted_in BOOLEAN NOT NULL DEFAULT FALSE,
         ADD COLUMN sealed_monitoring_opted_in_at TIMESTAMPTZ NULL,
         ADD COLUMN sealed_monitoring_opted_in_by BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
         ADD COLUMN sealed_monitoring_reason_encrypted TEXT NULL,
         ADD COLUMN sealed_monitoring_revoked_at TIMESTAMPTZ NULL,
         ADD COLUMN sealed_monitoring_revoked_by BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
         ADD CONSTRAINT legal_cases_sealed_monitoring_opt_in_check
             CHECK (
                 sealed_monitoring_opted_in = FALSE
                 OR (sealed_monitoring_opted_in_at IS NOT NULL AND sealed_monitoring_reason_encrypted IS NOT NULL)
             )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX legal_cases_sealed_monitoring_opted_in_by_idx
         ON legal_cases (firm_id, sealed_monitoring_opted_in_by)
         WHERE sealed_monitoring_opted_in_by IS NOT NULL",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX legal_cases_sealed_monitoring_revoked_by_idx
         ON legal_cases (firm_id, sealed_monitoring_revoked_by)
         WHERE sealed_monitoring_revoked_by IS NOT NULL",
    )
    .statement()
    .await?;

    Ok(())
}

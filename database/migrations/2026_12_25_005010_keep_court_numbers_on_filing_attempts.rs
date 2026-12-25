//! Every number a court answers stays, encrypted, on the attempt that received it (#457, ADR 0079).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        // `recovery_key` names an answer that waited on the storage disk, so it is recorded only once.
        "ALTER TABLE filing_attempts
            ADD COLUMN protocol_number_encrypted TEXT NULL,
            ADD COLUMN secondary_protocol_encrypted TEXT NULL,
            ADD COLUMN recovery_key VARCHAR(36) NULL",
        "CREATE UNIQUE INDEX filing_attempts_recovery_key_unique
         ON filing_attempts (recovery_key) WHERE recovery_key IS NOT NULL",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

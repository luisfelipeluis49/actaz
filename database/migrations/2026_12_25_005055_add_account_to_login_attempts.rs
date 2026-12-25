use laravel::db::Transaction;

/// Lets a password reset clear every failed-login counter of one account (#519, ADR 0062). `email_hash` covers the
/// address together with the client's IP, so the rows of one account could not be found. Old rows stay without a value:
/// their locks end after 15 minutes and the daily job deletes them.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for statement in [
        "ALTER TABLE login_attempts ADD COLUMN account_hash VARCHAR(64) NULL",
        "CREATE INDEX login_attempts_account_idx ON login_attempts (account_hash)",
    ] {
        tx.query(statement).statement().await?;
    }
    Ok(())
}

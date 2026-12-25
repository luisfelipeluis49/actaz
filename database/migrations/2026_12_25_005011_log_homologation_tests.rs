//! A test send has its own action in the certificate log, and the daily limit counts it (#457).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE certificate_usage_logs DROP CONSTRAINT certificate_usage_logs_action_check",
        "ALTER TABLE certificate_usage_logs ADD CONSTRAINT certificate_usage_logs_action_check
         CHECK (action IN
            ('enrolled', 'signed_hash', 'mni_auth', 'rpa_auth', 'revoked_purged', 'homologation_test'))",
        "CREATE INDEX certificate_usage_logs_homologation_idx
         ON certificate_usage_logs (court_code, created_at) WHERE action = 'homologation_test'",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

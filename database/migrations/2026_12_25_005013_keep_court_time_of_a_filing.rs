//! The date and time a court gave together with a number (#457, ADR 0079). It decides whether a filing was in time, so
//! it stays with the number even when the filing has to be registered by hand later.

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE filing_attempts ADD COLUMN court_filed_at TIMESTAMPTZ NULL",
        "ALTER TABLE filing_packages ADD COLUMN court_filed_at TIMESTAMPTZ NULL",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

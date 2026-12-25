//! The public website of a firm: on or off, and its own content (#495, ADR 0091).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        // Firms that exist keep their website. A new firm starts without one, whoever inserts it.
        "ALTER TABLE firms
            ADD COLUMN website_enabled BOOLEAN NOT NULL DEFAULT TRUE,
            ADD COLUMN public_site_content JSONB NULL
                CHECK (public_site_content IS NULL OR jsonb_typeof(public_site_content) = 'object')",
        "ALTER TABLE firms ALTER COLUMN website_enabled SET DEFAULT FALSE",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

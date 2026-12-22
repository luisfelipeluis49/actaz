use laravel::db::Transaction;

/// Contact context for assistant sessions and runs, and the indexes behind the polled panel and the stale-run sweep
/// (#393, ADR 0083).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE agent_sessions
             ADD COLUMN contact_id BIGINT NULL,
             ADD CONSTRAINT agent_sessions_contact_firm_fk FOREIGN KEY (firm_id, contact_id)
                 REFERENCES contacts(firm_id, id) ON DELETE SET NULL (contact_id)",
        "ALTER TABLE agent_runs
             ADD COLUMN contact_id BIGINT NULL,
             ADD CONSTRAINT agent_runs_contact_firm_fk FOREIGN KEY (firm_id, contact_id)
                 REFERENCES contacts(firm_id, id) ON DELETE SET NULL (contact_id)",
        "CREATE INDEX agent_sessions_contact ON agent_sessions (firm_id, contact_id) WHERE contact_id IS NOT NULL",
        "CREATE INDEX agent_runs_contact ON agent_runs (firm_id, contact_id) WHERE contact_id IS NOT NULL",
        "CREATE INDEX agent_runs_user_recent ON agent_runs (firm_id, user_id, id DESC)",
        "CREATE INDEX agent_runs_in_execution ON agent_runs (updated_at) WHERE status = 'running'",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

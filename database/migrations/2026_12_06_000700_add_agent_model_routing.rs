use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE agent_runs
            ADD COLUMN routing_mode TEXT NOT NULL DEFAULT 'automatico'",
        "ALTER TABLE agent_messages
            ADD COLUMN requested_tier TEXT,
            ADD COLUMN routing_purpose TEXT,
            ADD COLUMN routing_reason_code TEXT,
            ADD COLUMN routing_capped BOOLEAN NOT NULL DEFAULT FALSE,
            ADD COLUMN routing_degraded BOOLEAN NOT NULL DEFAULT FALSE,
            ADD COLUMN routing_escalated BOOLEAN NOT NULL DEFAULT FALSE,
            ADD COLUMN fallback_used BOOLEAN NOT NULL DEFAULT FALSE",
        "CREATE INDEX agent_messages_firm_created_at
            ON agent_messages (firm_id, created_at) INCLUDE (total_tokens)",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

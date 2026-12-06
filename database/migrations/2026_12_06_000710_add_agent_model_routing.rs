use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE agent_runs
            ADD COLUMN routing_mode TEXT NOT NULL DEFAULT 'automatico'",
        "ALTER TABLE agent_messages
            DROP CONSTRAINT agent_messages_role_check,
            ADD CONSTRAINT agent_messages_role_check CHECK (role IN ('user', 'classifier', 'orchestrator', 'subagent', 'synthesiser'))",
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
        "CREATE TABLE ai_usage_events (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            purpose TEXT NOT NULL,
            tier TEXT NOT NULL,
            model TEXT,
            total_tokens BIGINT NOT NULL DEFAULT 0 CHECK (total_tokens >= 0),
            created_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
        "CREATE INDEX ai_usage_events_firm_created_at
            ON ai_usage_events (firm_id, created_at) INCLUDE (total_tokens)",
        "CREATE FUNCTION ai_usage_events_append_only() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP = 'DELETE'
                   AND coalesce(current_setting('actaz.erasure', true), '') = 'on' THEN
                    RETURN OLD;
                END IF;
                RAISE EXCEPTION 'ai usage events are append-only';
            END;
        $$",
        "CREATE TRIGGER ai_usage_events_append_only
            BEFORE UPDATE OR DELETE ON ai_usage_events
            FOR EACH ROW EXECUTE FUNCTION ai_usage_events_append_only()",
        "CREATE TRIGGER ai_usage_events_no_truncate
            BEFORE TRUNCATE ON ai_usage_events
            FOR EACH STATEMENT EXECUTE FUNCTION ai_usage_events_append_only()",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

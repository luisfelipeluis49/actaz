use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "INSERT INTO permissions (key, area, description, created_at, updated_at)
         VALUES ('agentes.auditar', 'law', 'Auditar sessões e execuções dos agentes de IA', now(), now())
         ON CONFLICT (key) DO NOTHING",
        "INSERT INTO profile_permission (profile_id, permission_id)
         SELECT p.id, perm.id
         FROM profiles p, permissions perm
         WHERE p.name = 'Administrator' AND perm.key = 'agentes.auditar'
         ON CONFLICT DO NOTHING",
        "ALTER TABLE agent_messages
            ADD COLUMN tier TEXT,
            ADD COLUMN latency_ms BIGINT",
        "ALTER TABLE agent_tool_calls
            ADD COLUMN cited_refs_json TEXT",
        "ALTER TABLE agent_tool_calls
            ADD CONSTRAINT agent_tool_calls_firm_id_id_key UNIQUE (firm_id, id)",
        "CREATE TABLE agent_tool_call_cases (
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            tool_call_id BIGINT NOT NULL,
            run_id BIGINT NOT NULL,
            legal_case_id BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            PRIMARY KEY (firm_id, tool_call_id, legal_case_id),
            FOREIGN KEY (firm_id, tool_call_id) REFERENCES agent_tool_calls(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, run_id) REFERENCES agent_runs(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, legal_case_id) REFERENCES legal_cases(firm_id, id) ON DELETE RESTRICT
        )",
        "CREATE INDEX agent_tool_call_cases_case_run
            ON agent_tool_call_cases (firm_id, legal_case_id, run_id)",
        "CREATE FUNCTION agent_tool_call_cases_append_only() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP = 'DELETE'
                   AND coalesce(current_setting('actaz.erasure', true), '') = 'on' THEN
                    RETURN OLD;
                END IF;
                RAISE EXCEPTION 'agent tool call cases are append-only';
            END;
        $$",
        "CREATE TRIGGER agent_tool_call_cases_append_only
            BEFORE UPDATE OR DELETE ON agent_tool_call_cases
            FOR EACH ROW EXECUTE FUNCTION agent_tool_call_cases_append_only()",
        "CREATE TRIGGER agent_tool_call_cases_no_truncate
            BEFORE TRUNCATE ON agent_tool_call_cases
            FOR EACH STATEMENT EXECUTE FUNCTION agent_tool_call_cases_append_only()",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

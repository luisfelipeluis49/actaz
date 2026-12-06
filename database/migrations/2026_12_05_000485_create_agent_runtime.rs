use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "INSERT INTO permissions (key, area, description, created_at, updated_at)
         VALUES ('agentes.usar', 'law', 'Usar o Assistente de IA no ERP', now(), now())
         ON CONFLICT (key) DO NOTHING",
        "INSERT INTO profile_permission (profile_id, permission_id)
         SELECT p.id, perm.id
         FROM profiles p, permissions perm
         WHERE p.name = 'Administrator' AND perm.key = 'agentes.usar'
         ON CONFLICT DO NOTHING",
        "CREATE TABLE agent_sessions (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
            legal_case_id BIGINT,
            title_encrypted TEXT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            FOREIGN KEY (firm_id, legal_case_id) REFERENCES legal_cases(firm_id, id) ON DELETE RESTRICT
        )",
        "CREATE INDEX agent_sessions_firm_user_recent ON agent_sessions (firm_id, user_id, updated_at DESC, id DESC)",
        "CREATE TABLE agent_runs (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            session_id BIGINT NOT NULL,
            user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
            legal_case_id BIGINT,
            status TEXT NOT NULL CHECK (status IN ('queued', 'running', 'completed', 'partial', 'failed')),
            prompt_encrypted TEXT NOT NULL,
            plan_json_encrypted TEXT,
            answer_encrypted TEXT,
            citations_json_encrypted TEXT,
            error_code TEXT,
            token_budget BIGINT NOT NULL,
            tokens_used BIGINT NOT NULL DEFAULT 0,
            started_at TIMESTAMPTZ,
            finished_at TIMESTAMPTZ,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            FOREIGN KEY (firm_id, session_id) REFERENCES agent_sessions(firm_id, id) ON DELETE CASCADE,
            FOREIGN KEY (firm_id, legal_case_id) REFERENCES legal_cases(firm_id, id) ON DELETE RESTRICT
        )",
        "CREATE INDEX agent_runs_session_recent ON agent_runs (firm_id, session_id, id DESC)",
        "CREATE TABLE agent_subtasks (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            run_id BIGINT NOT NULL,
            agent_type TEXT NOT NULL CHECK (agent_type IN ('processo', 'prazos', 'financeiro', 'documentos')),
            status TEXT NOT NULL CHECK (status IN ('queued', 'running', 'done', 'failed')),
            objective_encrypted TEXT NOT NULL,
            output_encrypted TEXT,
            error_message TEXT,
            steps_used INTEGER NOT NULL DEFAULT 0,
            tokens_used BIGINT NOT NULL DEFAULT 0,
            started_at TIMESTAMPTZ,
            finished_at TIMESTAMPTZ,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            FOREIGN KEY (firm_id, run_id) REFERENCES agent_runs(firm_id, id) ON DELETE CASCADE
        )",
        "CREATE INDEX agent_subtasks_run ON agent_subtasks (firm_id, run_id, id ASC)",
        "CREATE TABLE agent_messages (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            session_id BIGINT NOT NULL,
            run_id BIGINT NOT NULL,
            subtask_id BIGINT,
            role TEXT NOT NULL CHECK (role IN ('user', 'orchestrator', 'subagent', 'synthesiser')),
            content_encrypted TEXT NOT NULL,
            provider TEXT,
            model TEXT,
            finish_reason TEXT,
            input_tokens BIGINT,
            output_tokens BIGINT,
            thought_tokens BIGINT,
            total_tokens BIGINT,
            request_id TEXT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            FOREIGN KEY (firm_id, session_id) REFERENCES agent_sessions(firm_id, id) ON DELETE CASCADE,
            FOREIGN KEY (firm_id, run_id) REFERENCES agent_runs(firm_id, id) ON DELETE CASCADE,
            FOREIGN KEY (firm_id, subtask_id) REFERENCES agent_subtasks(firm_id, id) ON DELETE CASCADE
        )",
        "CREATE INDEX agent_messages_run ON agent_messages (firm_id, run_id, id ASC)",
        "CREATE TABLE agent_tool_calls (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            run_id BIGINT NOT NULL,
            subtask_id BIGINT NOT NULL,
            tool_name TEXT NOT NULL,
            argument_ids_json TEXT NOT NULL,
            outcome TEXT NOT NULL CHECK (outcome IN ('ok', 'not_found', 'denied', 'sealed_placeholder', 'error')),
            result_encrypted TEXT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            FOREIGN KEY (firm_id, run_id) REFERENCES agent_runs(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, subtask_id) REFERENCES agent_subtasks(firm_id, id) ON DELETE RESTRICT
        )",
        "CREATE INDEX agent_tool_calls_run ON agent_tool_calls (firm_id, run_id, id ASC)",
        "CREATE FUNCTION agent_tool_calls_append_only() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP = 'UPDATE'
                   AND (coalesce(current_setting('actaz.agent_key_rotation', true), '') = 'on'
                        OR coalesce(current_setting('actaz.erasure', true), '') = 'on')
                   AND (to_jsonb(NEW) - 'result_encrypted') = (to_jsonb(OLD) - 'result_encrypted') THEN
                    RETURN NEW;
                END IF;
                RAISE EXCEPTION 'agent tool calls are append-only';
            END;
        $$",
        "CREATE TRIGGER agent_tool_calls_append_only
            BEFORE UPDATE OR DELETE ON agent_tool_calls
            FOR EACH ROW EXECUTE FUNCTION agent_tool_calls_append_only()",
        "CREATE TRIGGER agent_tool_calls_no_truncate
            BEFORE TRUNCATE ON agent_tool_calls
            FOR EACH STATEMENT EXECUTE FUNCTION agent_tool_calls_append_only()",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

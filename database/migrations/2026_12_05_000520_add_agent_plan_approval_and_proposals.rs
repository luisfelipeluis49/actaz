use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE vault_documents DROP CONSTRAINT IF EXISTS vault_documents_mime_type_check",
        "ALTER TABLE vault_documents ADD CONSTRAINT vault_documents_mime_type_check
            CHECK (mime_type IN ('application/pdf', 'image/jpeg', 'image/png', 'text/plain'))",
        "ALTER TABLE agent_runs DROP CONSTRAINT IF EXISTS agent_runs_status_check",
        "ALTER TABLE agent_runs ADD CONSTRAINT agent_runs_status_check
            CHECK (status IN ('queued', 'aguardando_aprovacao', 'running', 'completed', 'partial', 'failed', 'cancelled'))",
        "ALTER TABLE agent_runs ADD COLUMN plan_revision BIGINT NOT NULL DEFAULT 0",
        "ALTER TABLE agent_runs ADD COLUMN plan_approved_by_id BIGINT REFERENCES users(id) ON DELETE RESTRICT",
        "ALTER TABLE agent_runs ADD COLUMN plan_approved_at TIMESTAMPTZ",
        "ALTER TABLE agent_runs ADD COLUMN plan_auto_approved BOOLEAN NOT NULL DEFAULT FALSE",
        "ALTER TABLE agent_runs ADD COLUMN plan_cancelled_by_id BIGINT REFERENCES users(id) ON DELETE RESTRICT",
        "ALTER TABLE agent_runs ADD COLUMN plan_cancelled_at TIMESTAMPTZ",
        "CREATE TABLE agent_plan_revisions (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            run_id BIGINT NOT NULL,
            user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
            revision BIGINT NOT NULL,
            action TEXT NOT NULL CHECK (action IN ('planned', 'edited', 'approved', 'cancelled')),
            before_plan_encrypted TEXT,
            after_plan_encrypted TEXT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            FOREIGN KEY (firm_id, run_id) REFERENCES agent_runs(firm_id, id) ON DELETE CASCADE
        )",
        "CREATE INDEX agent_plan_revisions_run ON agent_plan_revisions (firm_id, run_id, id ASC)",
        "CREATE FUNCTION agent_plan_revisions_append_only() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP = 'UPDATE'
                   AND (coalesce(current_setting('actaz.agent_key_rotation', true), '') = 'on'
                        OR coalesce(current_setting('actaz.erasure', true), '') = 'on')
                   AND (to_jsonb(NEW) - 'before_plan_encrypted' - 'after_plan_encrypted')
                       = (to_jsonb(OLD) - 'before_plan_encrypted' - 'after_plan_encrypted') THEN
                    RETURN NEW;
                END IF;
                RAISE EXCEPTION 'agent plan revisions are append-only';
            END;
        $$",
        "CREATE TRIGGER agent_plan_revisions_append_only
            BEFORE UPDATE OR DELETE ON agent_plan_revisions
            FOR EACH ROW EXECUTE FUNCTION agent_plan_revisions_append_only()",
        "CREATE TRIGGER agent_plan_revisions_no_truncate
            BEFORE TRUNCATE ON agent_plan_revisions
            FOR EACH STATEMENT EXECUTE FUNCTION agent_plan_revisions_append_only()",
        "CREATE TABLE agent_proposals (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            session_id BIGINT NOT NULL,
            run_id BIGINT NOT NULL,
            subtask_id BIGINT NOT NULL,
            legal_case_id BIGINT,
            agent_type TEXT NOT NULL CHECK (agent_type IN ('processo', 'prazos', 'financeiro', 'documentos')),
            kind TEXT NOT NULL CHECK (kind IN ('create_task', 'save_vault_draft', 'propose_memory')),
            status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'approved', 'rejected')),
            title_encrypted TEXT NOT NULL,
            payload_encrypted TEXT NOT NULL,
            decided_by_id BIGINT REFERENCES users(id) ON DELETE RESTRICT,
            decided_at TIMESTAMPTZ,
            executed_record_type TEXT,
            executed_record_id BIGINT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            FOREIGN KEY (firm_id, session_id) REFERENCES agent_sessions(firm_id, id) ON DELETE CASCADE,
            FOREIGN KEY (firm_id, run_id) REFERENCES agent_runs(firm_id, id) ON DELETE CASCADE,
            FOREIGN KEY (firm_id, subtask_id) REFERENCES agent_subtasks(firm_id, id) ON DELETE CASCADE,
            FOREIGN KEY (firm_id, legal_case_id) REFERENCES legal_cases(firm_id, id) ON DELETE RESTRICT
        )",
        "CREATE INDEX agent_proposals_run ON agent_proposals (firm_id, run_id, id ASC)",
        "CREATE INDEX agent_proposals_session_status ON agent_proposals (firm_id, session_id, status, id DESC)",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

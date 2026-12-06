use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "CREATE TABLE connector_oauth_states (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            provider TEXT NOT NULL CHECK (provider IN ('microsoft_365')),
            session_id_hash CHAR(64) NOT NULL,
            state_hash CHAR(64) NOT NULL UNIQUE,
            code_verifier_encrypted TEXT NOT NULL,
            expires_at TIMESTAMPTZ NOT NULL,
            used_at TIMESTAMPTZ,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
        "CREATE INDEX connector_oauth_states_lookup ON connector_oauth_states (firm_id, user_id, expires_at)",
        "CREATE TABLE connector_connections (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            provider TEXT NOT NULL CHECK (provider IN ('microsoft_365')),
            status TEXT NOT NULL CHECK (status IN ('connected','reconnect_required')),
            account_label_encrypted TEXT,
            access_token_encrypted TEXT NOT NULL,
            refresh_token_encrypted TEXT NOT NULL,
            expires_at TIMESTAMPTZ NOT NULL,
            scopes TEXT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, user_id, provider)
        )",
        "CREATE TABLE connector_audit_logs (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            user_id BIGINT NOT NULL,
            provider TEXT NOT NULL CHECK (provider IN ('microsoft_365')),
            event TEXT NOT NULL CHECK (event IN ('connect','disconnect','refresh_failed','agent_search','import')),
            drive_id TEXT,
            item_id TEXT,
            etag TEXT,
            vault_document_id BIGINT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
        "CREATE INDEX connector_audit_logs_firm_recent ON connector_audit_logs (firm_id, id DESC)",
        "CREATE FUNCTION connector_audit_logs_append_only() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN RAISE EXCEPTION 'connector audit logs are append-only'; END;
        $$",
        "CREATE TRIGGER connector_audit_logs_append_only BEFORE UPDATE OR DELETE OR TRUNCATE ON connector_audit_logs
            FOR EACH STATEMENT EXECUTE FUNCTION connector_audit_logs_append_only()",
        "ALTER TABLE vault_documents
            ADD COLUMN external_connector TEXT,
            ADD COLUMN external_drive_id TEXT,
            ADD COLUMN external_item_id TEXT,
            ADD COLUMN external_etag TEXT",
        "CREATE UNIQUE INDEX vault_documents_external_source_etag_unique
            ON vault_documents (firm_id, external_connector, external_drive_id, external_item_id, external_etag)
            WHERE deleted_at IS NULL AND external_connector IS NOT NULL",
        "ALTER TABLE agent_proposals DROP CONSTRAINT IF EXISTS agent_proposals_kind_check",
        "ALTER TABLE agent_proposals ADD CONSTRAINT agent_proposals_kind_check
            CHECK (kind IN ('create_task', 'save_vault_draft', 'propose_memory', 'importar_arquivo_externo'))",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

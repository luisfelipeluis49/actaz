use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "CREATE UNIQUE INDEX filing_proofs_firm_id_id_unique ON filing_proofs (firm_id,id)",
        "ALTER TABLE filing_proofs
            ADD COLUMN source_cleanup_pending BOOLEAN NOT NULL DEFAULT FALSE,
            ADD COLUMN source_cleanup_disk TEXT,
            ADD COLUMN source_cleanup_path TEXT",
        "CREATE TABLE vault_documents (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            title_encrypted TEXT NOT NULL,
            kind TEXT NOT NULL CHECK (kind IN ('contract','petition','power_of_attorney','evidence','receipt','other')),
            legal_case_id BIGINT,
            contact_id BIGINT,
            uploaded_by_id BIGINT,
            retention_obligation BOOLEAN NOT NULL DEFAULT FALSE,
            erased_at TIMESTAMPTZ,
            disk TEXT NOT NULL,
            storage_path TEXT NOT NULL,
            data_key_encrypted TEXT NOT NULL,
            mime_type TEXT NOT NULL CHECK (mime_type IN ('application/pdf','image/jpeg','image/png')),
            size_bytes BIGINT NOT NULL CHECK (size_bytes BETWEEN 1 AND 10485760),
            sha256 CHAR(64) NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
            source_filing_proof_id BIGINT,
            deleted_at TIMESTAMPTZ,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            UNIQUE (firm_id, storage_path),
            UNIQUE (firm_id, source_filing_proof_id),
            FOREIGN KEY (firm_id, legal_case_id) REFERENCES legal_cases(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, contact_id) REFERENCES contacts(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, source_filing_proof_id) REFERENCES filing_proofs(firm_id, id) ON DELETE RESTRICT
        )",
        "CREATE INDEX vault_documents_firm_recent ON vault_documents (firm_id, deleted_at, created_at DESC, id DESC)",
        "CREATE INDEX vault_documents_case ON vault_documents (firm_id, legal_case_id, id DESC) WHERE deleted_at IS NULL",
        "CREATE TABLE vault_access_logs (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL,
            document_id BIGINT NOT NULL,
            user_id BIGINT NOT NULL,
            action TEXT NOT NULL CHECK (action IN ('view','download','upload','delete')),
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            FOREIGN KEY (firm_id, document_id) REFERENCES vault_documents(firm_id, id) ON DELETE RESTRICT
        )",
        "CREATE INDEX vault_access_logs_document ON vault_access_logs (firm_id, document_id, id)",
        "CREATE FUNCTION vault_access_logs_append_only() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN RAISE EXCEPTION 'vault access logs are append-only'; END;
        $$",
        "CREATE TRIGGER vault_access_logs_append_only BEFORE UPDATE OR DELETE OR TRUNCATE ON vault_access_logs
            FOR EACH STATEMENT EXECUTE FUNCTION vault_access_logs_append_only()",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // 1. Firm-level review requirement toggle.
    tx.query(
        "ALTER TABLE firm_security_policies
         ADD COLUMN require_document_review BOOLEAN NOT NULL DEFAULT FALSE",
    )
    .statement()
    .await?;

    // 2. Lifecycle, versioning, digitization metadata, integrity, and retention columns on vault_documents.
    tx.query(
        "ALTER TABLE vault_documents
         ADD COLUMN lifecycle_state VARCHAR(24) NOT NULL DEFAULT 'arquivado',
         ADD COLUMN requires_review BOOLEAN NOT NULL DEFAULT FALSE,
         ADD COLUMN draft_author_id BIGINT NULL,
         ADD COLUMN current_version_number INTEGER NOT NULL DEFAULT 1,
         ADD COLUMN revision BIGINT NOT NULL DEFAULT 1,
         ADD COLUMN document_origin VARCHAR(20) NOT NULL DEFAULT 'nato_digital',
         ADD COLUMN digitized_at DATE NULL,
         ADD COLUMN digitized_by_name_encrypted TEXT NULL,
         ADD COLUMN digitization_document_type VARCHAR(120) NULL,
         ADD COLUMN digitization_process_encrypted TEXT NULL,
         ADD COLUMN last_integrity_check_at TIMESTAMPTZ NULL,
         ADD COLUMN last_integrity_status VARCHAR(20) NULL,
         ADD COLUMN archived_at TIMESTAMPTZ NULL,
         ADD COLUMN retention_ends_on DATE NULL,
         ADD COLUMN legal_hold BOOLEAN NOT NULL DEFAULT FALSE,
         ADD COLUMN legal_hold_reason_encrypted TEXT NULL,
         ADD COLUMN legal_hold_by_id BIGINT NULL,
         ADD COLUMN legal_hold_at TIMESTAMPTZ NULL,
         ADD CONSTRAINT vault_documents_lifecycle_state_check
             CHECK (lifecycle_state IN (
                 'solicitado', 'rascunho', 'em_revisao', 'aprovado',
                 'em_assinatura', 'assinado', 'arquivado', 'retencao', 'descartado'
             )),
         ADD CONSTRAINT vault_documents_origin_check
             CHECK (document_origin IN ('nato_digital', 'digitalizado')),
         ADD CONSTRAINT vault_documents_integrity_status_check
             CHECK (last_integrity_status IS NULL OR last_integrity_status IN ('ok', 'corrupted'))",
    )
    .statement()
    .await?;

    tx.query(
        "UPDATE vault_documents
         SET lifecycle_state = 'descartado'
         WHERE erased_at IS NOT NULL",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX vault_documents_lifecycle_idx
         ON vault_documents (firm_id, lifecycle_state, deleted_at, id DESC)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX vault_documents_retention_due_idx
         ON vault_documents (firm_id, retention_ends_on)
         WHERE erased_at IS NULL AND retention_ends_on IS NOT NULL",
    )
    .statement()
    .await?;

    // 3. Immutable encrypted version history.
    tx.query(
        "CREATE TABLE vault_document_versions (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL,
            document_id BIGINT NOT NULL,
            version_number INTEGER NOT NULL CHECK (version_number >= 1),
            disk TEXT NOT NULL,
            storage_path TEXT NOT NULL,
            data_key_encrypted TEXT NOT NULL,
            mime_type TEXT NOT NULL,
            size_bytes BIGINT NOT NULL CHECK (size_bytes >= 1),
            sha256 CHAR(64) NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
            uploaded_by_id BIGINT NULL,
            change_note_encrypted TEXT NULL,
            restored_from_version_id BIGINT NULL REFERENCES vault_document_versions(id) ON DELETE SET NULL,
            erased_at TIMESTAMPTZ NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, document_id, version_number),
            UNIQUE (firm_id, storage_path),
            FOREIGN KEY (firm_id, document_id) REFERENCES vault_documents(firm_id, id) ON DELETE RESTRICT
        )",
    )
    .statement()
    .await?;

    tx.query(
        "INSERT INTO vault_document_versions (
            firm_id, document_id, version_number, disk, storage_path, data_key_encrypted,
            mime_type, size_bytes, sha256, uploaded_by_id, created_at
         )
         SELECT firm_id, id, 1, disk, storage_path, data_key_encrypted,
                mime_type, size_bytes, sha256, uploaded_by_id, created_at
         FROM vault_documents
         WHERE erased_at IS NULL",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE FUNCTION reject_vault_document_version_mutation() RETURNS trigger AS $$
        BEGIN
            IF (current_setting('actaz.erasure', true) = 'on'
                OR current_setting('actaz.vault_key_rotation', true) = 'on')
               AND TG_OP IN ('UPDATE', 'DELETE') THEN
                RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
            END IF;
            RAISE EXCEPTION 'vault_document_versions is immutable';
        END;
        $$ LANGUAGE plpgsql",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TRIGGER vault_document_versions_immutable
         BEFORE UPDATE OR DELETE ON vault_document_versions
         FOR EACH ROW EXECUTE FUNCTION reject_vault_document_version_mutation()",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TRIGGER vault_document_versions_no_truncate
         BEFORE TRUNCATE ON vault_document_versions
         FOR EACH STATEMENT EXECUTE FUNCTION reject_vault_document_version_mutation()",
    )
    .statement()
    .await?;

    // 4. Append-only lifecycle log.
    tx.query(
        "CREATE TABLE vault_document_lifecycle_logs (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL,
            document_id BIGINT NOT NULL,
            user_id BIGINT NULL,
            user_pseudonym VARCHAR(120) NULL,
            from_state VARCHAR(24) NULL,
            to_state VARCHAR(24) NOT NULL,
            reason_encrypted TEXT NULL,
            outside_platform_signed BOOLEAN NOT NULL DEFAULT FALSE,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            FOREIGN KEY (firm_id, document_id) REFERENCES vault_documents(firm_id, id) ON DELETE RESTRICT
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX vault_document_lifecycle_logs_doc_idx
         ON vault_document_lifecycle_logs (firm_id, document_id, id DESC)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE FUNCTION reject_vault_lifecycle_log_mutation() RETURNS trigger AS $$
        BEGIN
            IF (current_setting('actaz.erasure', true) = 'on'
                OR current_setting('actaz.vault_key_rotation', true) = 'on')
               AND TG_OP IN ('UPDATE', 'DELETE') THEN
                RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
            END IF;
            RAISE EXCEPTION 'vault_document_lifecycle_logs is append-only';
        END;
        $$ LANGUAGE plpgsql",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TRIGGER vault_document_lifecycle_logs_append_only
         BEFORE UPDATE OR DELETE ON vault_document_lifecycle_logs
         FOR EACH ROW EXECUTE FUNCTION reject_vault_lifecycle_log_mutation()",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TRIGGER vault_document_lifecycle_logs_no_truncate
         BEFORE TRUNCATE ON vault_document_lifecycle_logs
         FOR EACH STATEMENT EXECUTE FUNCTION reject_vault_lifecycle_log_mutation()",
    )
    .statement()
    .await?;

    // 5. Per-category firm retention policies with legal floor.
    tx.query(
        "CREATE TABLE vault_retention_policies (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            document_kind TEXT NOT NULL CHECK (document_kind IN (
                'contract', 'petition', 'power_of_attorney', 'evidence', 'receipt', 'other'
            )),
            retention_years INTEGER NOT NULL,
            legal_floor_years INTEGER NOT NULL CHECK (legal_floor_years >= 1),
            updated_by_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, document_kind),
            CHECK (retention_years >= legal_floor_years)
        )",
    )
    .statement()
    .await?;

    // 6. Disposal requests, items, and immutable disposal terms.
    tx.query(
        "CREATE TABLE vault_disposal_requests (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            requested_by_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            requested_by_pseudonym VARCHAR(120) NULL,
            reason_encrypted TEXT NOT NULL,
            status VARCHAR(20) NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'approved', 'rejected')),
            decided_by_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            decided_by_pseudonym VARCHAR(120) NULL,
            decided_at TIMESTAMPTZ NULL,
            decision_note_encrypted TEXT NULL,
            revision BIGINT NOT NULL DEFAULT 1,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id)
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TABLE vault_disposal_request_items (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL,
            disposal_request_id BIGINT NOT NULL,
            document_id BIGINT NOT NULL,
            sha256 CHAR(64) NOT NULL,
            FOREIGN KEY (firm_id, disposal_request_id) REFERENCES vault_disposal_requests(firm_id, id) ON DELETE CASCADE,
            FOREIGN KEY (firm_id, document_id) REFERENCES vault_documents(firm_id, id) ON DELETE RESTRICT,
            UNIQUE (firm_id, disposal_request_id, document_id)
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TABLE vault_disposal_terms (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            disposal_request_id BIGINT NOT NULL,
            requested_by_id BIGINT NULL,
            requested_by_pseudonym VARCHAR(120) NULL,
            approved_by_id BIGINT NULL,
            approved_by_pseudonym VARCHAR(120) NULL,
            reason_encrypted TEXT NOT NULL,
            items_json JSONB NOT NULL,
            disposed_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            FOREIGN KEY (firm_id, disposal_request_id) REFERENCES vault_disposal_requests(firm_id, id) ON DELETE RESTRICT
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE FUNCTION reject_vault_disposal_term_mutation() RETURNS trigger AS $$
        BEGIN
            IF (current_setting('actaz.erasure', true) = 'on'
                OR current_setting('actaz.vault_key_rotation', true) = 'on')
               AND TG_OP IN ('UPDATE', 'DELETE') THEN
                RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
            END IF;
            RAISE EXCEPTION 'vault_disposal_terms is append-only';
        END;
        $$ LANGUAGE plpgsql",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TRIGGER vault_disposal_terms_append_only
         BEFORE UPDATE OR DELETE ON vault_disposal_terms
         FOR EACH ROW EXECUTE FUNCTION reject_vault_disposal_term_mutation()",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TRIGGER vault_disposal_terms_no_truncate
         BEFORE TRUNCATE ON vault_disposal_terms
         FOR EACH STATEMENT EXECUTE FUNCTION reject_vault_disposal_term_mutation()",
    )
    .statement()
    .await?;

    // 7. Seed GED permissions and grant them to Administrator profiles.
    tx.query(
        "INSERT INTO permissions (key, area, description, created_at, updated_at)
         VALUES
            ('documentos.gerir_ciclo', 'law', 'Gerenciar ciclo de vida, versões e retenção de documentos do Cofre', now(), now()),
            ('documentos.descartar', 'law', 'Solicitar e aprovar eliminação de documentos e configurar prazos de retenção', now(), now())
         ON CONFLICT (key) DO NOTHING",
    )
    .statement()
    .await?;

    tx.query(
        "INSERT INTO profile_permission (profile_id, permission_id)
         SELECT pr.id, pe.id
         FROM profiles pr
         JOIN permissions pe ON pe.key IN ('documentos.gerir_ciclo', 'documentos.descartar')
         WHERE pr.name = 'Administrator'
         ON CONFLICT (profile_id, permission_id) DO NOTHING",
    )
    .statement()
    .await?;

    Ok(())
}

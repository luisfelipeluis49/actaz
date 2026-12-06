use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "INSERT INTO permissions (key, area, description, created_at, updated_at)
         VALUES ('documentos.validar', 'law', 'Validar documentos exigidos de clientes', now(), now())
         ON CONFLICT (key) DO NOTHING",
        "INSERT INTO profile_permission (profile_id, permission_id)
         SELECT p.id, perm.id
         FROM profiles p, permissions perm
         WHERE p.name = 'Administrator' AND perm.key = 'documentos.validar'
         ON CONFLICT DO NOTHING",
        "CREATE TABLE document_requirements (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            legal_case_id BIGINT NOT NULL,
            contact_id BIGINT NOT NULL,
            vault_document_id BIGINT,
            label_encrypted TEXT NOT NULL,
            expected_kind TEXT NOT NULL CHECK (expected_kind IN (
                'rg_cnh',
                'cpf',
                'comprovante_residencia',
                'procuracao',
                'contrato_social',
                'certidao',
                'comprovante_renda',
                'outro'
            )),
            max_age_days INTEGER CHECK (max_age_days IS NULL OR max_age_days > 0),
            status TEXT NOT NULL CHECK (status IN (
                'pendente',
                'recebido',
                'em_validacao',
                'validado',
                'requer_atencao',
                'recusado'
            )),
            manual_validation BOOLEAN NOT NULL DEFAULT FALSE,
            reviewed_by_id BIGINT REFERENCES users(id) ON DELETE RESTRICT,
            reviewed_at TIMESTAMPTZ,
            review_notes_encrypted TEXT,
            created_by_id BIGINT REFERENCES users(id) ON DELETE RESTRICT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            FOREIGN KEY (firm_id, legal_case_id) REFERENCES legal_cases(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, contact_id) REFERENCES contacts(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, vault_document_id) REFERENCES vault_documents(firm_id, id) ON DELETE RESTRICT
        )",
        "CREATE INDEX document_requirements_firm_case ON document_requirements (firm_id, legal_case_id, id ASC)",
        "CREATE INDEX document_requirements_firm_contact ON document_requirements (firm_id, contact_id)",
        "CREATE TABLE document_validation_results (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            requirement_id BIGINT NOT NULL,
            vault_document_id BIGINT NOT NULL,
            requested_by_id BIGINT REFERENCES users(id) ON DELETE RESTRICT,
            outcome TEXT NOT NULL CHECK (outcome IN ('ok', 'requer_atencao', 'manual', 'sealed', 'error')),
            detected_kind TEXT NOT NULL CHECK (detected_kind IN (
                'rg_cnh',
                'cpf',
                'comprovante_residencia',
                'procuracao',
                'contrato_social',
                'certidao',
                'comprovante_renda',
                'outro',
                'indeterminado'
            )),
            kind_matches BOOLEAN,
            legibility TEXT NOT NULL CHECK (legibility IN ('ok', 'poor', 'unreadable', 'indeterminado')),
            detected_issue_date DATE,
            detected_expiry_date DATE,
            age_days INTEGER,
            within_max_age BOOLEAN,
            holder_name_matches TEXT NOT NULL CHECK (holder_name_matches IN ('match', 'mismatch', 'indeterminado')),
            completeness TEXT NOT NULL CHECK (completeness IN ('complete', 'incomplete', 'indeterminado')),
            confidence TEXT NOT NULL CHECK (confidence IN ('high', 'medium', 'low', 'indeterminado')),
            issues_json_encrypted TEXT NOT NULL,
            summary_encrypted TEXT,
            provider TEXT,
            model TEXT,
            finish_reason TEXT,
            input_tokens BIGINT,
            output_tokens BIGINT,
            thought_tokens BIGINT,
            total_tokens BIGINT,
            request_id TEXT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            FOREIGN KEY (firm_id, requirement_id) REFERENCES document_requirements(firm_id, id) ON DELETE CASCADE,
            FOREIGN KEY (firm_id, vault_document_id) REFERENCES vault_documents(firm_id, id) ON DELETE RESTRICT
        )",
        "CREATE INDEX document_validation_results_req ON document_validation_results (firm_id, requirement_id, id DESC)",
        "CREATE FUNCTION document_validation_results_append_only() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP = 'UPDATE' THEN
                    IF coalesce(current_setting('actaz.document_validation_key_rotation', true), '') = 'on'
                       AND (to_jsonb(NEW) - 'issues_json_encrypted' - 'summary_encrypted')
                         = (to_jsonb(OLD) - 'issues_json_encrypted' - 'summary_encrypted') THEN
                        RETURN NEW;
                    END IF;
                    IF (coalesce(current_setting('actaz.erasure', true), '') = 'on'
                        OR coalesce(current_setting('actaz.crm_erasure', true), '') = 'on')
                       AND (to_jsonb(NEW) - 'issues_json_encrypted' - 'summary_encrypted' - 'detected_issue_date' - 'detected_expiry_date')
                         = (to_jsonb(OLD) - 'issues_json_encrypted' - 'summary_encrypted' - 'detected_issue_date' - 'detected_expiry_date') THEN
                        RETURN NEW;
                    END IF;
                ELSIF TG_OP = 'DELETE' THEN
                    IF coalesce(current_setting('actaz.crm_erasure', true), '') = 'on'
                       OR coalesce(current_setting('actaz.erasure', true), '') = 'on' THEN
                        RETURN OLD;
                    END IF;
                END IF;
                RAISE EXCEPTION 'document validation results are append-only';
            END;
        $$",
        "CREATE TRIGGER document_validation_results_append_only
            BEFORE UPDATE OR DELETE ON document_validation_results
            FOR EACH ROW EXECUTE FUNCTION document_validation_results_append_only()",
        "CREATE TRIGGER document_validation_results_no_truncate
            BEFORE TRUNCATE ON document_validation_results
            FOR EACH STATEMENT EXECUTE FUNCTION document_validation_results_append_only()",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

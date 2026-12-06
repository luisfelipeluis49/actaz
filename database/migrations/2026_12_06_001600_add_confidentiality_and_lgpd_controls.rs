use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // 1. Confidentiality levels on legal_cases and vault_documents.
    tx.query(
        "ALTER TABLE legal_cases
         ADD COLUMN confidentiality_level VARCHAR(20) NOT NULL DEFAULT 'normal',
         ADD CONSTRAINT legal_cases_confidentiality_level_check
             CHECK (confidentiality_level IN ('normal', 'confidencial', 'sigiloso'))",
    )
    .statement()
    .await?;

    tx.query(
        "UPDATE legal_cases SET confidentiality_level = 'sigiloso' WHERE is_sealed = true",
    )
    .statement()
    .await?;

    tx.query(
        "ALTER TABLE vault_documents
         ADD COLUMN confidentiality_level VARCHAR(20) NOT NULL DEFAULT 'normal',
         ADD CONSTRAINT vault_documents_confidentiality_level_check
             CHECK (confidentiality_level IN ('normal', 'confidencial', 'sigiloso'))",
    )
    .statement()
    .await?;

    // 2. Append-only access log for confidential cases and vault documents.
    tx.query(
        "CREATE TABLE confidential_access_logs (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL,
            resource_type VARCHAR(20) NOT NULL,
            resource_id BIGINT NOT NULL,
            legal_case_id BIGINT NULL,
            user_id BIGINT NULL,
            user_pseudonym VARCHAR(120) NULL,
            action VARCHAR(20) NOT NULL,
            purpose VARCHAR(120) NULL,
            accessed_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            CONSTRAINT confidential_access_logs_resource_type_check
                CHECK (resource_type IN ('legal_case', 'vault_document')),
            CONSTRAINT confidential_access_logs_action_check
                CHECK (action IN ('open', 'download'))
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX confidential_access_logs_resource_idx
         ON confidential_access_logs (firm_id, resource_type, resource_id, accessed_at DESC)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX confidential_access_logs_case_idx
         ON confidential_access_logs (firm_id, legal_case_id, accessed_at DESC)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE FUNCTION reject_confidential_access_log_mutation() RETURNS trigger AS $$
        BEGIN
            IF current_setting('actaz.erasure', true) = 'on' AND TG_OP IN ('UPDATE', 'DELETE') THEN
                RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
            END IF;
            RAISE EXCEPTION 'confidential_access_logs is append-only';
        END;
        $$ LANGUAGE plpgsql",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TRIGGER confidential_access_logs_append_only
         BEFORE UPDATE OR DELETE ON confidential_access_logs
         FOR EACH ROW EXECUTE FUNCTION reject_confidential_access_log_mutation()",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TRIGGER confidential_access_logs_no_truncate
         BEFORE TRUNCATE ON confidential_access_logs
         FOR EACH STATEMENT EXECUTE FUNCTION reject_confidential_access_log_mutation()",
    )
    .statement()
    .await?;

    // 3. Break-glass emergency access requests (never for sigiloso).
    tx.query(
        "CREATE TABLE break_glass_requests (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            legal_case_id BIGINT NOT NULL REFERENCES legal_cases(id) ON DELETE CASCADE,
            requester_user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            justification_encrypted TEXT NOT NULL,
            status VARCHAR(20) NOT NULL DEFAULT 'pending',
            decided_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            decided_at TIMESTAMPTZ NULL,
            decision_note_encrypted TEXT NULL,
            expires_at TIMESTAMPTZ NULL,
            revision BIGINT NOT NULL DEFAULT 1,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            CONSTRAINT break_glass_requests_status_check
                CHECK (status IN ('pending', 'approved', 'rejected', 'expired', 'revoked'))
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX break_glass_requests_lookup_idx
         ON break_glass_requests (firm_id, legal_case_id, requester_user_id, status)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE UNIQUE INDEX break_glass_requests_one_open_per_user_idx
         ON break_glass_requests (firm_id, legal_case_id, requester_user_id)
         WHERE status IN ('pending', 'approved')",
    )
    .statement()
    .await?;

    // 4. In-app notifications (used for break-glass alerts to case team).
    tx.query(
        "CREATE TABLE in_app_notifications (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            kind VARCHAR(64) NOT NULL,
            title VARCHAR(255) NOT NULL,
            body TEXT NOT NULL,
            link_url VARCHAR(255) NULL,
            read_at TIMESTAMPTZ NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX in_app_notifications_user_unread_idx
         ON in_app_notifications (firm_id, user_id, read_at, created_at DESC)",
    )
    .statement()
    .await?;

    // 5. Per-firm security policy & controller defaults.
    tx.query(
        "CREATE TABLE firm_security_policies (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL UNIQUE REFERENCES firms(id) ON DELETE CASCADE,
            default_case_confidentiality_level VARCHAR(20) NOT NULL DEFAULT 'confidencial',
            default_vault_confidentiality_level VARCHAR(20) NOT NULL DEFAULT 'normal',
            idle_timeout_minutes INTEGER NULL,
            max_session_age_hours INTEGER NULL,
            require_2fa_for_admins BOOLEAN NOT NULL DEFAULT false,
            min_password_length INTEGER NOT NULL DEFAULT 8,
            require_password_complexity BOOLEAN NOT NULL DEFAULT false,
            anpd_notification_deadline_text VARCHAR(255) NOT NULL DEFAULT '3 dias úteis (prazo referencial da ANPD — validar com advogado antes do lançamento)',
            last_key_rotation_at TIMESTAMPTZ NULL,
            backups_note TEXT NULL,
            revision BIGINT NOT NULL DEFAULT 1,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            CONSTRAINT firm_security_policies_default_case_level_check
                CHECK (default_case_confidentiality_level IN ('normal', 'confidencial')),
            CONSTRAINT firm_security_policies_default_vault_level_check
                CHECK (default_vault_confidentiality_level IN ('normal', 'confidencial'))
        )",
    )
    .statement()
    .await?;

    // 6. Per-user 2FA TOTP & recovery codes.
    tx.query(
        "CREATE TABLE user_two_factor (
            id BIGSERIAL PRIMARY KEY,
            user_id BIGINT NOT NULL UNIQUE REFERENCES users(id) ON DELETE CASCADE,
            totp_secret_encrypted TEXT NOT NULL,
            recovery_codes_hashes_encrypted TEXT NOT NULL,
            enabled_at TIMESTAMPTZ NULL,
            failed_attempts INTEGER NOT NULL DEFAULT 0,
            locked_until TIMESTAMPTZ NULL,
            last_used_step BIGINT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .statement()
    .await?;

    // 7. Failed-login throttling & lockout tracking.
    tx.query(
        "CREATE TABLE login_attempts (
            id BIGSERIAL PRIMARY KEY,
            email_hash VARCHAR(64) NOT NULL UNIQUE,
            failed_attempts INTEGER NOT NULL DEFAULT 0,
            locked_until TIMESTAMPTZ NULL,
            last_failed_at TIMESTAMPTZ NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .statement()
    .await?;

    // 8. Bulk export audit & per-user rate limit log.
    tx.query(
        "CREATE TABLE export_logs (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            export_kind VARCHAR(64) NOT NULL,
            row_count BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX export_logs_user_recent_idx
         ON export_logs (firm_id, user_id, created_at DESC)",
    )
    .statement()
    .await?;

    // 9. Security incident register & append-only events (Art. 48 LGPD).
    tx.query(
        "CREATE TABLE security_incidents (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            reported_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            title VARCHAR(255) NOT NULL,
            incident_type VARCHAR(64) NOT NULL,
            detected_at TIMESTAMPTZ NOT NULL,
            systems_affected TEXT NOT NULL,
            data_categories_affected TEXT NOT NULL,
            estimated_subjects_count INTEGER NULL,
            severity VARCHAR(20) NOT NULL,
            relevant_risk BOOLEAN NOT NULL DEFAULT false,
            containment_measures_encrypted TEXT NOT NULL,
            status VARCHAR(30) NOT NULL DEFAULT 'aberto',
            anpd_notified_at TIMESTAMPTZ NULL,
            subjects_notified_at TIMESTAMPTZ NULL,
            anpd_deadline_at TIMESTAMPTZ NULL,
            checklist_json JSONB NOT NULL DEFAULT '{}'::jsonb,
            revision BIGINT NOT NULL DEFAULT 1,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            CONSTRAINT security_incidents_type_check
                CHECK (incident_type IN ('vazamento', 'acesso_indevido', 'indisponibilidade', 'perda_dispositivo', 'outro')),
            CONSTRAINT security_incidents_severity_check
                CHECK (severity IN ('baixo', 'medio', 'alto', 'critico')),
            CONSTRAINT security_incidents_status_check
                CHECK (status IN ('aberto', 'em_contencao', 'comunicado_anpd', 'encerrado'))
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX security_incidents_firm_status_idx
         ON security_incidents (firm_id, status, detected_at DESC)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TABLE security_incident_events (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL,
            incident_id BIGINT NOT NULL REFERENCES security_incidents(id) ON DELETE CASCADE,
            actor_user_id BIGINT NULL,
            actor_pseudonym VARCHAR(120) NULL,
            event_type VARCHAR(64) NOT NULL,
            summary_encrypted TEXT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE FUNCTION reject_security_incident_event_mutation() RETURNS trigger AS $$
        BEGIN
            IF current_setting('actaz.erasure', true) = 'on' AND TG_OP IN ('UPDATE', 'DELETE') THEN
                RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
            END IF;
            RAISE EXCEPTION 'security_incident_events is append-only';
        END;
        $$ LANGUAGE plpgsql",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TRIGGER security_incident_events_append_only
         BEFORE UPDATE OR DELETE ON security_incident_events
         FOR EACH ROW EXECUTE FUNCTION reject_security_incident_event_mutation()",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TRIGGER security_incident_events_no_truncate
         BEFORE TRUNCATE ON security_incident_events
         FOR EACH STATEMENT EXECUTE FUNCTION reject_security_incident_event_mutation()",
    )
    .statement()
    .await?;

    // 10. Controller records (DPO/Encarregado, RIPD, review reminder).
    tx.query(
        "CREATE TABLE lgpd_governance_records (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL UNIQUE REFERENCES firms(id) ON DELETE CASCADE,
            dpo_name VARCHAR(255) NULL,
            dpo_email VARCHAR(255) NULL,
            dpo_phone VARCHAR(50) NULL,
            ripd_vault_document_id BIGINT NULL REFERENCES vault_documents(id) ON DELETE SET NULL,
            ripd_version VARCHAR(64) NULL,
            ripd_date DATE NULL,
            last_reviewed_on DATE NULL,
            reviewed_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            notes_encrypted TEXT NULL,
            revision BIGINT NOT NULL DEFAULT 1,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .statement()
    .await?;

    Ok(())
}

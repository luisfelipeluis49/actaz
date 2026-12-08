use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE data_subject_requests (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            contact_id BIGINT NULL,
            request_type VARCHAR(64) NOT NULL,
            channel VARCHAR(32) NOT NULL,
            received_on DATE NOT NULL,
            due_on DATE NOT NULL,
            simplified_replied_at TIMESTAMPTZ NULL,
            status VARCHAR(32) NOT NULL,
            identity_verified_at TIMESTAMPTZ NULL,
            identity_verified_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            identity_verification_method_encrypted TEXT NULL,
            created_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            decided_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            decided_at TIMESTAMPTZ NULL,
            decision_reason_encrypted TEXT NULL,
            response_text_encrypted TEXT NULL,
            response_sent_at TIMESTAMPTZ NULL,
            response_channel VARCHAR(32) NULL,
            export_vault_document_id BIGINT NULL REFERENCES vault_documents(id) ON DELETE SET NULL,
            export_status VARCHAR(32) NULL,
            export_expires_at TIMESTAMPTZ NULL,
            export_error_code VARCHAR(64) NULL,
            export_claimed_at TIMESTAMPTZ NULL,
            correction_task_id BIGINT NULL REFERENCES tasks(id) ON DELETE SET NULL,
            pseudonymized_at TIMESTAMPTZ NULL,
            revision BIGINT NOT NULL DEFAULT 1,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            CONSTRAINT data_subject_requests_contact_firm_fk
                FOREIGN KEY (firm_id, contact_id) REFERENCES contacts(firm_id, id) ON DELETE SET NULL (contact_id),
            CONSTRAINT data_subject_requests_type_check
                CHECK (request_type IN (
                    'confirmacao',
                    'acesso',
                    'correcao',
                    'anonimizacao_bloqueio_eliminacao',
                    'portabilidade',
                    'eliminacao',
                    'informacao_compartilhamento',
                    'revogacao_consentimento'
                )),
            CONSTRAINT data_subject_requests_channel_check
                CHECK (channel IN ('manual', 'website_form', 'website_chatbot', 'whatsapp', 'client_portal')),
            CONSTRAINT data_subject_requests_status_check
                CHECK (status IN (
                    'recebida',
                    'identidade_pendente',
                    'em_analise',
                    'atendida',
                    'negada_parcial',
                    'negada',
                    'cancelada'
                )),
            CONSTRAINT data_subject_requests_export_status_check
                CHECK (export_status IS NULL OR export_status IN ('pending', 'processing', 'ready', 'failed', 'expired')),
            CONSTRAINT data_subject_requests_response_channel_check
                CHECK (response_channel IS NULL OR response_channel IN ('portal', 'manual'))
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX data_subject_requests_firm_status_due_idx
         ON data_subject_requests (firm_id, status, due_on)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX data_subject_requests_firm_contact_idx
         ON data_subject_requests (firm_id, contact_id)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX data_subject_requests_firm_created_idx
         ON data_subject_requests (firm_id, created_at DESC)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TABLE data_subject_request_events (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            request_id BIGINT NOT NULL,
            actor_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            actor_kind VARCHAR(32) NOT NULL,
            event_type VARCHAR(64) NOT NULL,
            from_status VARCHAR(32) NULL,
            to_status VARCHAR(32) NULL,
            summary_encrypted TEXT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            CONSTRAINT data_subject_request_events_request_firm_fk
                FOREIGN KEY (firm_id, request_id) REFERENCES data_subject_requests(firm_id, id) ON DELETE CASCADE,
            CONSTRAINT data_subject_request_events_actor_kind_check
                CHECK (actor_kind IN ('staff', 'portal_client', 'system'))
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX data_subject_request_events_firm_request_idx
         ON data_subject_request_events (firm_id, request_id, id)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE OR REPLACE FUNCTION reject_data_subject_request_event_mutation() RETURNS TRIGGER AS $$
         BEGIN
             IF current_setting('actaz.erasure', true) = 'on'
                OR current_setting('actaz.crm_erasure', true) = 'on'
                OR current_setting('actaz.lgpd_key_rotation', true) = 'on' THEN
                 IF TG_OP = 'DELETE' THEN
                     RETURN OLD;
                 END IF;
                 RETURN NEW;
             END IF;
             RAISE EXCEPTION 'data_subject_request_events is append-only';
         END;
         $$ LANGUAGE plpgsql",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TRIGGER data_subject_request_events_append_only
         BEFORE UPDATE OR DELETE ON data_subject_request_events
         FOR EACH ROW EXECUTE FUNCTION reject_data_subject_request_event_mutation()",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TRIGGER data_subject_request_events_no_truncate
         BEFORE TRUNCATE ON data_subject_request_events
         FOR EACH STATEMENT EXECUTE FUNCTION reject_data_subject_request_event_mutation()",
    )
    .statement()
    .await?;

    tx.query(
        "ALTER TABLE vault_documents DROP CONSTRAINT IF EXISTS vault_documents_mime_type_check",
    )
    .statement()
    .await?;

    tx.query(
        "ALTER TABLE vault_documents ADD CONSTRAINT vault_documents_mime_type_check CHECK (
            mime_type IN (
                'application/pdf',
                'application/zip',
                'text/plain',
                'image/jpeg',
                'image/png',
                'image/webp',
                'image/heic',
                'image/heif',
                'audio/mpeg',
                'audio/mp3',
                'audio/wav',
                'audio/m4a',
                'audio/ogg',
                'audio/webm',
                'video/mp4',
                'video/webm'
            )
        )",
    )
    .statement()
    .await?;

    Ok(())
}

//! Electronic signatures (#67, ADR 0068): signature requests for approved Vault documents, their signers (PII encrypted
//! with APP_KEY) and the append-only event trail. Events carry no personal data, so erasure never has to touch them.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE signature_requests (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            vault_document_id BIGINT NULL,
            vault_version_number INTEGER NOT NULL,
            pre_sign_sha256 VARCHAR(64) NOT NULL,
            status VARCHAR(16) NOT NULL DEFAULT 'pending',
            provider VARCHAR(20) NULL,
            provider_ref VARCHAR(160) NULL,
            callback_token_sha256 VARCHAR(64) NULL,
            signed_sha256 VARCHAR(64) NULL,
            signed_version_id BIGINT NULL,
            created_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            sent_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            cancelled_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            sent_at TIMESTAMPTZ NULL,
            signed_at TIMESTAMPTZ NULL,
            cancelled_at TIMESTAMPTZ NULL,
            revision BIGINT NOT NULL DEFAULT 1,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            CONSTRAINT signature_requests_status_check CHECK (status IN (
                'pending', 'sending', 'sent', 'signed', 'refused', 'cancelled', 'failed'
            )),
            CONSTRAINT signature_requests_sha256_check CHECK (char_length(pre_sign_sha256) = 64),
            CONSTRAINT signature_requests_document_firm_fk
                FOREIGN KEY (firm_id, vault_document_id) REFERENCES vault_documents(firm_id, id) ON DELETE SET NULL (vault_document_id)
        )",
    )
    .statement()
    .await?;

    tx.query("CREATE UNIQUE INDEX signature_requests_provider_ref_unique ON signature_requests (provider_ref) WHERE provider_ref IS NOT NULL")
        .statement()
        .await?;
    tx.query("CREATE INDEX signature_requests_status_idx ON signature_requests (firm_id, status, id)")
        .statement()
        .await?;
    tx.query("CREATE INDEX signature_requests_document_idx ON signature_requests (firm_id, vault_document_id)")
        .statement()
        .await?;

    // Signers. Names and e-mails are personal data and are sealed with APP_KEY; `contact_id` links a signer to a CRM
    // contact so merge, erasure and LGPD export can follow it.
    tx.query(
        "CREATE TABLE signature_signers (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            request_id BIGINT NOT NULL,
            position INTEGER NOT NULL,
            name_encrypted TEXT NOT NULL,
            email_encrypted TEXT NOT NULL,
            contact_id BIGINT NULL,
            status VARCHAR(16) NOT NULL DEFAULT 'pending',
            signed_at TIMESTAMPTZ NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (request_id, position),
            CONSTRAINT signature_signers_status_check CHECK (status IN ('pending', 'signed', 'refused')),
            CONSTRAINT signature_signers_position_check CHECK (position BETWEEN 1 AND 10),
            CONSTRAINT signature_signers_request_fk FOREIGN KEY (firm_id, request_id)
                REFERENCES signature_requests(firm_id, id) ON DELETE CASCADE,
            CONSTRAINT signature_signers_contact_firm_fk
                FOREIGN KEY (firm_id, contact_id) REFERENCES contacts(firm_id, id) ON DELETE SET NULL (contact_id)
        )",
    )
    .statement()
    .await?;
    tx.query("CREATE INDEX signature_signers_contact_idx ON signature_signers (firm_id, contact_id)")
        .statement()
        .await?;

    // Append-only trail. Only member removal (actor → NULL plus pseudonym) may update it, inside `with_erasure`.
    tx.query(
        "CREATE TABLE signature_events (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            request_id BIGINT NOT NULL REFERENCES signature_requests(id) ON DELETE CASCADE,
            action VARCHAR(40) NOT NULL,
            from_status VARCHAR(16) NULL,
            to_status VARCHAR(16) NULL,
            actor_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            actor_pseudonym VARCHAR(64) NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .statement()
    .await?;
    tx.query("CREATE INDEX signature_events_request_idx ON signature_events (firm_id, request_id, id)")
        .statement()
        .await?;

    tx.query(
        "CREATE FUNCTION reject_signature_event_mutation() RETURNS trigger AS $$
        BEGIN
            IF current_setting('actaz.erasure', true) = 'on' AND TG_OP = 'UPDATE' THEN
                RETURN NEW;
            END IF;
            RAISE EXCEPTION 'signature_events is append-only';
        END;
        $$ LANGUAGE plpgsql",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TRIGGER signature_events_append_only
         BEFORE UPDATE OR DELETE ON signature_events
         FOR EACH ROW EXECUTE FUNCTION reject_signature_event_mutation()",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TRIGGER signature_events_no_truncate
         BEFORE TRUNCATE ON signature_events
         FOR EACH STATEMENT EXECUTE FUNCTION reject_signature_event_mutation()",
    )
    .statement()
    .await?;

    Ok(())
}

//! Firm e-CNPJ A1 certificate custody vault, strictly separate from lawyer `filing_credentials` (#439, ADR 0086).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    alter_firms_for_nfse_cert_custody(tx).await?;
    create_firm_certificates_table(tx).await?;
    create_firm_certificate_usage_logs_table(tx).await?;
    Ok(())
}

async fn alter_firms_for_nfse_cert_custody(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE firms
            ADD COLUMN nfse_cert_custody_enabled BOOLEAN NOT NULL DEFAULT FALSE,
            ADD COLUMN nfse_cert_opted_in_at TIMESTAMPTZ NULL,
            ADD COLUMN nfse_cert_opted_in_by BIGINT NULL REFERENCES users(id) ON DELETE SET NULL",
    )
    .statement()
    .await?;
    Ok(())
}

async fn create_firm_certificates_table(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE firm_certificates (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            label VARCHAR(160) NOT NULL,
            subject_cn VARCHAR(255) NOT NULL,
            cnpj VARCHAR(14) NOT NULL,
            issuer_cn VARCHAR(255) NULL,
            serial_number VARCHAR(128) NOT NULL,
            fingerprint_sha256 VARCHAR(64) NOT NULL,
            not_before TIMESTAMPTZ NOT NULL,
            expires_at TIMESTAMPTZ NOT NULL,
            status VARCHAR(32) NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'revoked', 'expired')),
            uploaded_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            consented_at TIMESTAMPTZ NOT NULL,
            consent_version VARCHAR(32) NOT NULL,
            wrapped_dek TEXT NULL,
            pfx_ciphertext BYTEA NULL,
            pin_ciphertext BYTEA NULL,
            revoked_at TIMESTAMPTZ NULL,
            revoked_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX firm_certificates_firm_status_idx
         ON firm_certificates (firm_id, status)",
    )
    .statement()
    .await?;
    Ok(())
}

async fn create_firm_certificate_usage_logs_table(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE firm_certificate_usage_logs (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            firm_certificate_id BIGINT NULL REFERENCES firm_certificates(id) ON DELETE SET NULL,
            user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            actor_pseudonym VARCHAR(64) NULL,
            nfse_document_id BIGINT NULL,
            action VARCHAR(48) NOT NULL
                CHECK (action IN ('enrolled', 'nfse_issue', 'nfse_query', 'nfse_cancel', 'revoked_purged')),
            outcome VARCHAR(32) NOT NULL CHECK (outcome IN ('ok', 'denied', 'error')),
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX firm_certificate_usage_logs_firm_cert_idx
         ON firm_certificate_usage_logs (firm_id, firm_certificate_id)",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX firm_certificate_usage_logs_firm_user_idx
         ON firm_certificate_usage_logs (firm_id, user_id)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE FUNCTION reject_firm_certificate_usage_log_mutation() RETURNS trigger AS $$
        BEGIN
            IF current_setting('actaz.erasure', true) = 'on' AND TG_OP IN ('UPDATE', 'DELETE') THEN
                IF TG_OP = 'DELETE' THEN
                    RETURN OLD;
                END IF;
                RETURN NEW;
            END IF;
            RAISE EXCEPTION 'firm_certificate_usage_logs is append-only';
        END;
        $$ LANGUAGE plpgsql",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TRIGGER firm_certificate_usage_logs_append_only
         BEFORE UPDATE OR DELETE ON firm_certificate_usage_logs
         FOR EACH ROW EXECUTE FUNCTION reject_firm_certificate_usage_log_mutation()",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TRIGGER firm_certificate_usage_logs_no_truncate
         BEFORE TRUNCATE ON firm_certificate_usage_logs
         FOR EACH STATEMENT EXECUTE FUNCTION reject_firm_certificate_usage_log_mutation()",
    )
    .statement()
    .await?;
    Ok(())
}

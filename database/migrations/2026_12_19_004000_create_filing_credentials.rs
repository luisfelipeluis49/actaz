use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    alter_firms_for_a1_custody(tx).await?;
    create_filing_credentials_table(tx).await?;
    create_certificate_usage_logs_table(tx).await?;
    Ok(())
}

async fn alter_firms_for_a1_custody(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE firms
            ADD COLUMN court_filing_a1_custody_enabled BOOLEAN NOT NULL DEFAULT FALSE,
            ADD COLUMN court_filing_a1_opted_in_at TIMESTAMPTZ NULL,
            ADD COLUMN court_filing_a1_opted_in_by BIGINT NULL REFERENCES users(id) ON DELETE SET NULL",
    )
    .statement()
    .await?;
    Ok(())
}

async fn create_filing_credentials_table(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE filing_credentials (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            kind VARCHAR(32) NOT NULL CHECK (kind IN ('cloud_a3', 'a1_pfx')),
            provider VARCHAR(64) NOT NULL CHECK (provider IN ('birdid', 'vidaas', 'safeid', 'a1_vault')),
            label VARCHAR(160) NOT NULL,
            subject_cn VARCHAR(255) NOT NULL,
            oab_masked VARCHAR(64) NULL,
            issuer_cn VARCHAR(255) NULL,
            serial_number VARCHAR(128) NULL,
            expires_at TIMESTAMPTZ NULL,
            status VARCHAR(32) NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'revoked', 'expired')),
            consented_at TIMESTAMPTZ NOT NULL,
            consent_version VARCHAR(32) NOT NULL,
            wrapped_dek TEXT NULL,
            pfx_ciphertext BYTEA NULL,
            pin_ciphertext BYTEA NULL,
            cloud_credential_ref_encrypted TEXT NULL,
            revoked_at TIMESTAMPTZ NULL,
            revoked_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX filing_credentials_firm_user_status_idx
         ON filing_credentials (firm_id, user_id, status)",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX filing_credentials_firm_status_idx
         ON filing_credentials (firm_id, status)",
    )
    .statement()
    .await?;
    Ok(())
}

async fn create_certificate_usage_logs_table(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE certificate_usage_logs (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            credential_id BIGINT NULL REFERENCES filing_credentials(id) ON DELETE SET NULL,
            user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            actor_pseudonym VARCHAR(64) NULL,
            filing_package_id BIGINT NULL REFERENCES filing_packages(id) ON DELETE SET NULL,
            action VARCHAR(48) NOT NULL
                CHECK (action IN ('enrolled', 'signed_hash', 'mni_auth', 'rpa_auth', 'revoked_purged')),
            outcome VARCHAR(32) NOT NULL CHECK (outcome IN ('ok', 'denied', 'error')),
            court_code VARCHAR(16) NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX certificate_usage_logs_firm_credential_idx
         ON certificate_usage_logs (firm_id, credential_id)",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX certificate_usage_logs_firm_user_idx
         ON certificate_usage_logs (firm_id, user_id)",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX certificate_usage_logs_firm_package_idx
         ON certificate_usage_logs (firm_id, filing_package_id)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE FUNCTION reject_certificate_usage_log_mutation() RETURNS trigger AS $$
        BEGIN
            IF current_setting('actaz.erasure', true) = 'on' AND TG_OP IN ('UPDATE', 'DELETE') THEN
                IF TG_OP = 'DELETE' THEN
                    RETURN OLD;
                END IF;
                RETURN NEW;
            END IF;
            RAISE EXCEPTION 'certificate_usage_logs is append-only';
        END;
        $$ LANGUAGE plpgsql",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TRIGGER certificate_usage_logs_append_only
         BEFORE UPDATE OR DELETE ON certificate_usage_logs
         FOR EACH ROW EXECUTE FUNCTION reject_certificate_usage_log_mutation()",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TRIGGER certificate_usage_logs_no_truncate
         BEFORE TRUNCATE ON certificate_usage_logs
         FOR EACH STATEMENT EXECUTE FUNCTION reject_certificate_usage_log_mutation()",
    )
    .statement()
    .await?;
    Ok(())
}

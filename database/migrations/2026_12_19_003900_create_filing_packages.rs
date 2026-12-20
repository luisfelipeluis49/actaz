use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    create_filing_packages_table(tx).await?;
    create_filing_package_attachments_table(tx).await?;
    create_filing_attempts_table(tx).await?;
    Ok(())
}

async fn create_filing_packages_table(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE filing_packages (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            legal_case_id BIGINT NOT NULL REFERENCES legal_cases(id) ON DELETE CASCADE,
            deadline_id BIGINT NULL REFERENCES deadlines(id) ON DELETE SET NULL,
            title VARCHAR(255) NOT NULL,
            cnj_number VARCHAR(32) NOT NULL,
            court_code VARCHAR(16) NOT NULL,
            court_system VARCHAR(32) NOT NULL,
            petition_kind VARCHAR(64) NOT NULL,
            classe_processual VARCHAR(255) NULL,
            assunto_processual VARCHAR(255) NULL,
            notes TEXT NULL,
            sealed_metadata_encrypted TEXT NULL,
            status VARCHAR(32) NOT NULL DEFAULT 'draft'
                CHECK (status IN ('draft', 'ready_for_confirmation', 'confirmed', 'submitting', 'filed', 'handoff_required', 'cancelled')),
            preflight_passed BOOLEAN NOT NULL DEFAULT FALSE,
            preflight_report JSONB NOT NULL DEFAULT '{}'::jsonb,
            created_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            confirmed_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            confirmed_at TIMESTAMPTZ NULL,
            confirmation_sha256 VARCHAR(64) NULL,
            double_check_required BOOLEAN NOT NULL DEFAULT FALSE,
            double_checked_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            double_checked_at TIMESTAMPTZ NULL,
            filed_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            filed_at TIMESTAMPTZ NULL,
            protocol_number_encrypted TEXT NULL,
            filing_proof_id BIGINT NULL REFERENCES filing_proofs(id) ON DELETE SET NULL,
            receipt_vault_document_id BIGINT NULL REFERENCES vault_documents(id) ON DELETE SET NULL,
            revision BIGINT NOT NULL DEFAULT 1,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )",
    )
    .statement()
    .await?;

    tx.query("CREATE INDEX filing_packages_firm_case_idx ON filing_packages (firm_id, legal_case_id)")
        .statement()
        .await?;
    tx.query("CREATE INDEX filing_packages_firm_status_idx ON filing_packages (firm_id, status)")
        .statement()
        .await?;
    tx.query("CREATE INDEX filing_packages_firm_deadline_idx ON filing_packages (firm_id, deadline_id)")
        .statement()
        .await?;
    Ok(())
}

async fn create_filing_package_attachments_table(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE filing_package_attachments (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            filing_package_id BIGINT NOT NULL REFERENCES filing_packages(id) ON DELETE CASCADE,
            vault_document_id BIGINT NOT NULL REFERENCES vault_documents(id) ON DELETE RESTRICT,
            role VARCHAR(32) NOT NULL
                CHECK (role IN ('petition', 'procuracao', 'evidence', 'guia', 'other')),
            position INTEGER NOT NULL,
            label VARCHAR(255) NOT NULL,
            sealed_label_encrypted TEXT NULL,
            document_sha256 VARCHAR(64) NOT NULL,
            size_bytes BIGINT NOT NULL,
            mime_type VARCHAR(128) NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            UNIQUE (filing_package_id, position)
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX filing_package_attachments_firm_pkg_idx
         ON filing_package_attachments (firm_id, filing_package_id)",
    )
    .statement()
    .await?;
    Ok(())
}

async fn create_filing_attempts_table(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE filing_attempts (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            filing_package_id BIGINT NOT NULL REFERENCES filing_packages(id) ON DELETE CASCADE,
            filer_channel VARCHAR(64) NOT NULL,
            actor_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            status VARCHAR(32) NOT NULL
                CHECK (status IN ('submitted', 'failed', 'handoff_required')),
            error_code VARCHAR(64) NULL,
            receipt_sha256 VARCHAR(64) NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX filing_attempts_firm_pkg_idx
         ON filing_attempts (firm_id, filing_package_id)",
    )
    .statement()
    .await?;
    Ok(())
}

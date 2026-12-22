//! NFS-e issuer settings (no hardcoded municipal/regime defaults) and deterministic invoice-linked NFS-e documents (#439, ADR 0086).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    create_firm_nfse_settings_table(tx).await?;
    create_nfse_documents_table(tx).await?;
    link_certificate_usage_logs(tx).await?;
    Ok(())
}

async fn create_firm_nfse_settings_table(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE firm_nfse_settings (
            firm_id BIGINT PRIMARY KEY REFERENCES firms(id) ON DELETE CASCADE,
            enabled BOOLEAN NOT NULL DEFAULT FALSE,
            environment VARCHAR(24) NOT NULL DEFAULT 'homologacao'
                CHECK (environment IN ('homologacao', 'producao')),
            production_confirmed_at TIMESTAMPTZ NULL,
            production_confirmed_by BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            cnpj VARCHAR(14) NULL,
            municipal_registration VARCHAR(32) NULL,
            municipality_ibge VARCHAR(7) NULL,
            municipality_convenio VARCHAR(24) NOT NULL DEFAULT 'desconhecido'
                CHECK (municipality_convenio IN ('desconhecido', 'emissor_nacional', 'emissor_proprio')),
            formerly_simples_migrated BOOLEAN NOT NULL DEFAULT FALSE,
            op_simp_nac VARCHAR(1) NULL CHECK (op_simp_nac IS NULL OR op_simp_nac IN ('1', '3')),
            reg_ap_trib_sn VARCHAR(1) NULL CHECK (reg_ap_trib_sn IS NULL OR reg_ap_trib_sn IN ('1', '2', '3')),
            reg_esp_trib VARCHAR(1) NOT NULL DEFAULT '0' CHECK (reg_esp_trib IN ('0', '6')),
            national_service_code VARCHAR(6) NULL,
            municipal_service_code VARCHAR(20) NULL,
            nbs_code VARCHAR(9) NULL,
            iss_rate_bps INTEGER NULL CHECK (iss_rate_bps IS NULL OR iss_rate_bps BETWEEN 0 AND 1000),
            dps_series VARCHAR(5) NULL,
            next_dps_number BIGINT NOT NULL DEFAULT 1 CHECK (next_dps_number >= 1),
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            CHECK (environment <> 'producao' OR production_confirmed_at IS NOT NULL)
        )",
    )
    .statement()
    .await?;
    Ok(())
}

async fn create_nfse_documents_table(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE nfse_documents (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            invoice_id BIGINT NOT NULL,
            provider VARCHAR(48) NOT NULL,
            environment VARCHAR(24) NOT NULL CHECK (environment IN ('homologacao', 'producao')),
            status VARCHAR(24) NOT NULL
                CHECK (status IN ('preparada', 'enviando', 'autorizada', 'rejeitada', 'incerta', 'cancelada', 'validada_teste')),
            dps_series VARCHAR(5) NOT NULL,
            dps_number BIGINT NOT NULL CHECK (dps_number >= 1),
            dps_id VARCHAR(64) NOT NULL,
            access_key VARCHAR(50) NULL,
            nfse_number VARCHAR(40) NULL,
            issued_at TIMESTAMPTZ NULL,
            dps_xml_encrypted TEXT NULL,
            authorized_xml_encrypted TEXT NULL,
            cancellation_xml_encrypted TEXT NULL,
            rejection_code VARCHAR(32) NULL,
            rejection_message TEXT NULL,
            rejection_guidance TEXT NULL,
            cancellation_reason_code VARCHAR(4) NULL,
            cancellation_reason_encrypted TEXT NULL,
            cancelled_at TIMESTAMPTZ NULL,
            cancelled_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            issued_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            last_checked_at TIMESTAMPTZ NULL,
            revision BIGINT NOT NULL DEFAULT 0,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            UNIQUE (firm_id, dps_id),
            FOREIGN KEY (firm_id, invoice_id) REFERENCES invoices(firm_id, id) ON DELETE RESTRICT
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE UNIQUE INDEX nfse_documents_one_active_per_invoice
         ON nfse_documents (firm_id, invoice_id)
         WHERE status IN ('preparada', 'enviando', 'autorizada', 'incerta')",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX nfse_documents_firm_invoice_idx
         ON nfse_documents (firm_id, invoice_id, id DESC)",
    )
    .statement()
    .await?;
    Ok(())
}

async fn link_certificate_usage_logs(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE firm_certificate_usage_logs
         ADD CONSTRAINT firm_certificate_usage_logs_nfse_doc_fk
         FOREIGN KEY (nfse_document_id) REFERENCES nfse_documents(id) ON DELETE SET NULL",
    )
    .statement()
    .await?;
    Ok(())
}

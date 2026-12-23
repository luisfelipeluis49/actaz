//! NFS-e issuer settings (no hardcoded municipal/regime defaults), deterministic invoice-linked
//! NFS-e documents, and guarded ADR 0039 trigger amendment for cancel-then-reissue (#439, ADR 0086).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    create_firm_nfse_settings_table(tx).await?;
    create_nfse_documents_table(tx).await?;
    link_certificate_usage_logs(tx).await?;
    amend_invoice_immutability_trigger_for_nfse_reissue(tx).await?;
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
            ibscbs_c_ind_op VARCHAR(6) NULL,
            ibscbs_cst VARCHAR(3) NULL,
            ibscbs_c_class_trib VARCHAR(6) NULL,
            iss_rate_bps INTEGER NULL CHECK (iss_rate_bps IS NULL OR iss_rate_bps BETWEEN 0 AND 999),
            dps_series VARCHAR(5) NULL,
            next_dps_number BIGINT NOT NULL DEFAULT 1 CHECK (next_dps_number >= 1),
            revision BIGINT NOT NULL DEFAULT 0,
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
                CHECK (status IN (
                    'preparada', 'enviando', 'autorizada', 'rejeitada',
                    'incerta', 'nao_localizada', 'cancelando', 'cancelada',
                    'validada_teste', 'encerrada_conflito'
                )),
            dps_series VARCHAR(5) NOT NULL,
            dps_number BIGINT NOT NULL CHECK (dps_number >= 1),
            dps_id VARCHAR(64) NOT NULL,
            issuer_cnpj VARCHAR(14) NOT NULL,
            taker_document_encrypted TEXT NULL,
            service_gross_cents BIGINT NOT NULL DEFAULT 0,
            certificate_id BIGINT NULL REFERENCES firm_certificates(id) ON DELETE SET NULL,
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
        "CREATE UNIQUE INDEX nfse_documents_one_active_per_invoice_env
         ON nfse_documents (firm_id, invoice_id, environment)
         WHERE status IN ('preparada', 'enviando', 'autorizada', 'incerta', 'nao_localizada', 'cancelando')",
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

/// Amends `guard_invoice()` (ADR 0039 -> ADR 0086): manual NFS-e records stay write-once,
/// while automated production notes mirrored onto `invoices.nsfe_*` may be cleared/replaced ONLY
/// when `actaz.invoice_nsfe_replace = 'on'` AND a confirmed `cancelada` production `nfse_documents`
/// row exists with no remaining `autorizada` row holding the previous number.
async fn amend_invoice_immutability_trigger_for_nfse_reissue(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"CREATE OR REPLACE FUNCTION guard_invoice() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE old_has_nsfe BOOLEAN;
            DECLARE can_replace_cancelled BOOLEAN;
            BEGIN
                IF TG_OP='DELETE' THEN
                    IF OLD.status='rascunho' AND COALESCE(current_setting('actaz.invoice_draft_delete',true),'')='on' THEN RETURN OLD; END IF;
                    RAISE EXCEPTION 'invoices are retained';
                END IF;
                IF TG_OP='UPDATE' AND OLD.status='rascunho' AND NEW.status='rascunho' THEN RETURN NEW; END IF;
                IF TG_OP='UPDATE' AND OLD.status IN ('emitida','cancelada')
                   AND COALESCE(current_setting('actaz.invoice_key_rotation',true),'')='on'
                   AND (NEW.service_description IS DISTINCT FROM OLD.service_description
                     OR NEW.free_text_encrypted IS DISTINCT FROM OLD.free_text_encrypted
                     OR NEW.nsfe_xml_encrypted IS DISTINCT FROM OLD.nsfe_xml_encrypted
                     OR NEW.cancellation_reason_encrypted IS DISTINCT FROM OLD.cancellation_reason_encrypted)
                   AND ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.status,NEW.invoice_number,NEW.issued_on,NEW.due_on,NEW.competence_month,
                       NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.csrf_cents,NEW.iss_cents,NEW.net_cents,NEW.csrf_cumulative_cents,
                       NEW.nsfe_number,NEW.nsfe_issued_on,NEW.receivable_title_id,NEW.expense_receivable_title_id,NEW.cancellation_txid,NEW.created_by,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.status,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                       OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.csrf_cents,OLD.iss_cents,OLD.net_cents,OLD.csrf_cumulative_cents,
                       OLD.nsfe_number,OLD.nsfe_issued_on,OLD.receivable_title_id,OLD.expense_receivable_title_id,OLD.cancellation_txid,OLD.created_by,OLD.created_at)
                THEN RETURN NEW; END IF;
                IF TG_OP='UPDATE' AND OLD.status='rascunho' AND NEW.status='emitida' THEN
                    IF COALESCE(current_setting('actaz.invoice_emit',true),'')<>'on' THEN RAISE EXCEPTION 'invoice emission requires the invoicing service transaction'; END IF;
                    IF ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.competence_month,NEW.created_by,NEW.created_at)
                       IS DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.competence_month,OLD.created_by,OLD.created_at)
                    THEN RAISE EXCEPTION 'invoice identity is immutable'; END IF;
                    IF NEW.receivable_title_id IS NULL AND NEW.gross_cents-NEW.irrf_cents-NEW.csrf_cents-NEW.iss_cents<>0 THEN
                        RAISE EXCEPTION 'invoice fee subtotal requires its linked fee receivable title';
                    END IF;
                    IF NEW.expense_receivable_title_id IS NULL AND NEW.expense_cents<>0 THEN
                        RAISE EXCEPTION 'invoice expense subtotal requires its linked reimbursement title';
                    END IF;
                    IF NEW.receivable_title_id IS NULL AND NEW.expense_receivable_title_id IS NULL THEN RAISE EXCEPTION 'invoice requires a receivable title'; END IF;
                    IF NEW.net_cents<>NEW.gross_cents+NEW.expense_cents-NEW.irrf_cents-NEW.csrf_cents-NEW.iss_cents THEN
                        RAISE EXCEPTION 'invoice net amount does not match its subtotals';
                    END IF;
                    IF EXISTS (SELECT 1 FROM invoice_items WHERE firm_id=NEW.firm_id AND invoice_id=NEW.id AND kind='tempo'
                       AND (minutes_snapshot IS NULL OR worked_on_snapshot IS NULL OR rate_cents_snapshot IS NULL OR band_code_snapshot IS NULL))
                    THEN RAISE EXCEPTION 'time invoice items require immutable issue snapshots'; END IF;
                    RETURN NEW;
                END IF;
                IF TG_OP='UPDATE' AND OLD.status IN ('emitida','cancelada') AND NEW.status=OLD.status
                   AND ROW(NEW.nsfe_number,NEW.nsfe_issued_on,NEW.nsfe_xml_encrypted) IS DISTINCT FROM ROW(OLD.nsfe_number,OLD.nsfe_issued_on,OLD.nsfe_xml_encrypted) THEN
                    old_has_nsfe:=OLD.nsfe_number IS NOT NULL OR OLD.nsfe_issued_on IS NOT NULL OR OLD.nsfe_xml_encrypted IS NOT NULL;
                    can_replace_cancelled:=COALESCE(current_setting('actaz.invoice_nsfe_replace',true),'')='on'
                        AND EXISTS (
                            SELECT 1 FROM nfse_documents d
                            WHERE d.firm_id=OLD.firm_id AND d.invoice_id=OLD.id
                              AND d.environment='producao' AND d.status='cancelada'
                        )
                        AND NOT EXISTS (
                            SELECT 1 FROM nfse_documents d
                            WHERE d.firm_id=OLD.firm_id AND d.invoice_id=OLD.id
                              AND d.environment='producao' AND d.status='autorizada'
                              AND d.nfse_number IS NOT DISTINCT FROM OLD.nsfe_number
                        );
                    IF (old_has_nsfe AND NOT can_replace_cancelled)
                       OR (NEW.nsfe_number IS NULL)<>(NEW.nsfe_issued_on IS NULL)
                       OR (COALESCE(current_setting('actaz.invoice_nsfe_replace',true),'')='on'
                           AND NEW.nsfe_number IS NULL AND NEW.nsfe_xml_encrypted IS NOT NULL)
                       OR ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.status,NEW.invoice_number,NEW.issued_on,NEW.due_on,NEW.competence_month,
                        NEW.service_description,NEW.free_text_encrypted,NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.csrf_cents,NEW.iss_cents,
                        NEW.net_cents,NEW.csrf_cumulative_cents,NEW.cancellation_reason_encrypted,NEW.receivable_title_id,NEW.expense_receivable_title_id,NEW.cancellation_txid,NEW.created_by,NEW.created_at)
                       IS DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.status,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                        OLD.service_description,OLD.free_text_encrypted,OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.csrf_cents,OLD.iss_cents,
                        OLD.net_cents,OLD.csrf_cumulative_cents,OLD.cancellation_reason_encrypted,OLD.receivable_title_id,OLD.expense_receivable_title_id,OLD.cancellation_txid,OLD.created_by,OLD.created_at)
                    THEN RAISE EXCEPTION 'NFS-e data is immutable after it is first recorded'; END IF;
                    RETURN NEW;
                END IF;
                IF TG_OP='UPDATE' AND OLD.status='emitida' AND NEW.status='cancelada'
                   AND COALESCE(current_setting('actaz.invoice_cancel',true),'')='on'
                   AND ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.invoice_number,NEW.issued_on,NEW.due_on,NEW.competence_month,
                       NEW.service_description,NEW.free_text_encrypted,NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.csrf_cents,NEW.iss_cents,
                       NEW.net_cents,NEW.csrf_cumulative_cents,NEW.nsfe_number,NEW.nsfe_issued_on,NEW.nsfe_xml_encrypted,NEW.receivable_title_id,
                       NEW.expense_receivable_title_id,NEW.created_by,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                       OLD.service_description,OLD.free_text_encrypted,OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.csrf_cents,OLD.iss_cents,
                       OLD.net_cents,OLD.csrf_cumulative_cents,OLD.nsfe_number,OLD.nsfe_issued_on,OLD.nsfe_xml_encrypted,OLD.receivable_title_id,
                       OLD.expense_receivable_title_id,OLD.created_by,OLD.created_at)
                THEN
                    NEW.cancellation_txid:=txid_current();
                    IF NEW.cancellation_reason_encrypted IS NULL THEN RAISE EXCEPTION 'cancellation reason is required'; END IF;
                    IF EXISTS (SELECT 1 FROM finance_title_settlements WHERE firm_id=OLD.firm_id AND title_id IN (OLD.receivable_title_id,OLD.expense_receivable_title_id) AND reversed_by_entry_id IS NULL)
                       OR (OLD.receivable_title_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM finance_titles WHERE firm_id=OLD.firm_id AND id=OLD.receivable_title_id AND status='cancelado' AND cancellation_reason_encrypted=NEW.cancellation_reason_encrypted))
                       OR (OLD.expense_receivable_title_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM finance_titles WHERE firm_id=OLD.firm_id AND id=OLD.expense_receivable_title_id AND status='cancelado' AND cancellation_reason_encrypted=NEW.cancellation_reason_encrypted))
                    THEN RAISE EXCEPTION 'invoice cancellation requires its unsettled receivable titles to be cancelled'; END IF;
                    RETURN NEW;
                END IF;
                RAISE EXCEPTION 'invoice state is immutable';
            END; $$"#,
    )
    .statement()
    .await?;
    Ok(())
}

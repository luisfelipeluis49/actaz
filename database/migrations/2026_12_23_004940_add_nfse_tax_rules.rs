//! Firm answers the national NFS-e layout 1.02 needs, the level of a public-law client, the ISS rate an invoice was
//! issued with, and the announced and returned totals of a note (#459, ADR 0086). No default: a missing answer blocks the emission.

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    add_tax_settings(tx).await?;
    tx.query(
        "ALTER TABLE finance_contact_documents
            ADD COLUMN public_body_level VARCHAR(1) NULL
                CHECK (public_body_level IN ('0', '1', '2', '3', '4'))",
    )
    .statement()
    .await?;
    tx.query(
        "ALTER TABLE invoices
            ADD COLUMN iss_rate_bps INTEGER NULL CHECK (iss_rate_bps BETWEEN 1 AND 10000)",
    )
    .statement()
    .await?;
    // Service value, CBS and IBS: as the preview announced them, and as the authority calculated them. `NULL` when
    // the provider does not split the fee, or the note does not state them.
    tx.query(
        "ALTER TABLE nfse_documents
            ADD COLUMN announced_total_cents BIGINT NULL CHECK (announced_total_cents >= 0),
            ADD COLUMN note_total_cents BIGINT NULL CHECK (note_total_cents >= 0)",
    )
    .statement()
    .await?;
    keep_invoice_iss_rate_immutable(tx).await
}

async fn add_tax_settings(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE firm_nfse_settings
            ADD COLUMN reg_ap_ibscbs_sn VARCHAR(1) NULL CHECK (reg_ap_ibscbs_sn IN ('1', '2', '3')),
            ADD COLUMN ibscbs_reduction_confirmed_at TIMESTAMPTZ NULL,
            ADD COLUMN ibscbs_reduction_confirmed_by BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            ADD COLUMN approx_federal_bps INTEGER NULL CHECK (approx_federal_bps BETWEEN 1 AND 10000),
            ADD COLUMN approx_state_bps INTEGER NULL CHECK (approx_state_bps BETWEEN 0 AND 10000),
            ADD COLUMN approx_city_bps INTEGER NULL CHECK (approx_city_bps BETWEEN 0 AND 10000),
            ADD COLUMN approx_source VARCHAR(160) NULL,
            ADD COLUMN approx_source_date DATE NULL,
            ADD CONSTRAINT firm_nfse_settings_approx_complete
                CHECK (num_nulls(approx_federal_bps, approx_state_bps, approx_city_bps, approx_source,
                    approx_source_date) IN (0, 5))",
    )
    .statement()
    .await?;
    Ok(())
}

/// `guard_invoice()` as in `2026_12_22_004910`, with `iss_rate_bps` among the values no later update changes.
async fn keep_invoice_iss_rate_immutable(tx: &mut Transaction<'_>) -> laravel::Result<()> {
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
                       NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.csrf_cents,NEW.iss_cents,NEW.iss_rate_bps,NEW.net_cents,NEW.csrf_cumulative_cents,
                       NEW.nsfe_number,NEW.nsfe_issued_on,NEW.receivable_title_id,NEW.expense_receivable_title_id,NEW.cancellation_txid,NEW.created_by,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.status,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                       OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.csrf_cents,OLD.iss_cents,OLD.iss_rate_bps,OLD.net_cents,OLD.csrf_cumulative_cents,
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
                        NEW.service_description,NEW.free_text_encrypted,NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.csrf_cents,NEW.iss_cents,NEW.iss_rate_bps,
                        NEW.net_cents,NEW.csrf_cumulative_cents,NEW.cancellation_reason_encrypted,NEW.receivable_title_id,NEW.expense_receivable_title_id,NEW.cancellation_txid,NEW.created_by,NEW.created_at)
                       IS DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.status,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                        OLD.service_description,OLD.free_text_encrypted,OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.csrf_cents,OLD.iss_cents,OLD.iss_rate_bps,
                        OLD.net_cents,OLD.csrf_cumulative_cents,OLD.cancellation_reason_encrypted,OLD.receivable_title_id,OLD.expense_receivable_title_id,OLD.cancellation_txid,OLD.created_by,OLD.created_at)
                    THEN RAISE EXCEPTION 'NFS-e data is immutable after it is first recorded'; END IF;
                    RETURN NEW;
                END IF;
                IF TG_OP='UPDATE' AND OLD.status='emitida' AND NEW.status='cancelada'
                   AND COALESCE(current_setting('actaz.invoice_cancel',true),'')='on'
                   AND ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.invoice_number,NEW.issued_on,NEW.due_on,NEW.competence_month,
                       NEW.service_description,NEW.free_text_encrypted,NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.csrf_cents,NEW.iss_cents,NEW.iss_rate_bps,
                       NEW.net_cents,NEW.csrf_cumulative_cents,NEW.nsfe_number,NEW.nsfe_issued_on,NEW.nsfe_xml_encrypted,NEW.receivable_title_id,
                       NEW.expense_receivable_title_id,NEW.created_by,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                       OLD.service_description,OLD.free_text_encrypted,OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.csrf_cents,OLD.iss_cents,OLD.iss_rate_bps,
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

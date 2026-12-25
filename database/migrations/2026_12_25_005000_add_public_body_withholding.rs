//! Who pays a fee when the payer has withholding rates of its own, and the rule an invoice was issued with (#479,
//! ADR 0039).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    add_payer_answers(tx).await?;
    add_withholding_rule(tx).await?;
    keep_withholding_rule_immutable(tx).await
}

/// `NULL` means that nobody answered. Both answers belong to the CNPJ and to `public_body_level`: a company of the Union
/// is not a public-law body (`0`), and only a state, the Federal District or a city can have the agreement on CSLL.
async fn add_payer_answers(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE finance_contact_documents
            ADD COLUMN federal_state_company BOOLEAN NULL,
            ADD COLUMN csll_agreement BOOLEAN NULL,
            ADD CONSTRAINT finance_contact_documents_federal_state_company
                CHECK (federal_state_company IS NULL OR public_body_level IS NOT DISTINCT FROM '0'),
            ADD CONSTRAINT finance_contact_documents_csll_agreement
                CHECK (csll_agreement IS NULL OR COALESCE(public_body_level IN ('2','3','4'), FALSE))",
    )
    .statement()
    .await?;
    Ok(())
}

/// `NULL` means the rates of an ordinary company, a typed amount, or an invoice from before the new rules.
async fn add_withholding_rule(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE invoices
            ADD COLUMN withholding_rule TEXT NULL CHECK (withholding_rule IN
                ('uniao','estatal_federal','estado_municipio','estado_municipio_convenio','escritorio_simples')),
            ADD CONSTRAINT invoices_withholding_rule_is_calculated
                CHECK (withholding_rule IS NULL
                    OR (typed_withheld_cents IS NULL AND contributions_calculated AND irrf_calculated))",
    )
    .statement()
    .await?;
    Ok(())
}

/// `guard_invoice()` as in `2026_12_24_004970`, with `withholding_rule` among the values no later update changes.
async fn keep_withholding_rule_immutable(tx: &mut Transaction<'_>) -> laravel::Result<()> {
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
                       NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.irrf_calculated,NEW.csll_cents,NEW.contributions_calculated,NEW.csrf_cents,NEW.typed_withheld_cents,NEW.typed_withheld_kind,NEW.iss_cents,NEW.iss_rate_bps,NEW.withholding_rule,NEW.net_cents,
                       NEW.nsfe_number,NEW.nsfe_issued_on,NEW.receivable_title_id,NEW.expense_receivable_title_id,NEW.cancellation_txid,NEW.created_by,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.status,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                       OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.irrf_calculated,OLD.csll_cents,OLD.contributions_calculated,OLD.csrf_cents,OLD.typed_withheld_cents,OLD.typed_withheld_kind,OLD.iss_cents,OLD.iss_rate_bps,OLD.withholding_rule,OLD.net_cents,
                       OLD.nsfe_number,OLD.nsfe_issued_on,OLD.receivable_title_id,OLD.expense_receivable_title_id,OLD.cancellation_txid,OLD.created_by,OLD.created_at)
                THEN RETURN NEW; END IF;
                IF TG_OP='UPDATE' AND OLD.status='rascunho' AND NEW.status='emitida' THEN
                    IF COALESCE(current_setting('actaz.invoice_emit',true),'')<>'on' THEN RAISE EXCEPTION 'invoice emission requires the invoicing service transaction'; END IF;
                    IF ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.competence_month,NEW.typed_withheld_cents,NEW.typed_withheld_kind,NEW.created_by,NEW.created_at)
                       IS DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.competence_month,OLD.typed_withheld_cents,OLD.typed_withheld_kind,OLD.created_by,OLD.created_at)
                    THEN RAISE EXCEPTION 'invoice identity is immutable'; END IF;
                    IF NEW.receivable_title_id IS NULL AND NEW.gross_cents-NEW.irrf_cents-NEW.csll_cents-NEW.csrf_cents-NEW.iss_cents-COALESCE(NEW.typed_withheld_cents,0)<>0 THEN
                        RAISE EXCEPTION 'invoice fee subtotal requires its linked fee receivable title';
                    END IF;
                    IF NEW.expense_receivable_title_id IS NULL AND NEW.expense_cents<>0 THEN
                        RAISE EXCEPTION 'invoice expense subtotal requires its linked reimbursement title';
                    END IF;
                    IF NEW.receivable_title_id IS NULL AND NEW.expense_receivable_title_id IS NULL THEN RAISE EXCEPTION 'invoice requires a receivable title'; END IF;
                    IF NEW.net_cents<>NEW.gross_cents+NEW.expense_cents-NEW.irrf_cents-NEW.csll_cents-NEW.csrf_cents-NEW.iss_cents-COALESCE(NEW.typed_withheld_cents,0) THEN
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
                        NEW.service_description,NEW.free_text_encrypted,NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.irrf_calculated,NEW.csll_cents,NEW.contributions_calculated,NEW.csrf_cents,NEW.typed_withheld_cents,NEW.typed_withheld_kind,NEW.iss_cents,NEW.iss_rate_bps,NEW.withholding_rule,
                        NEW.net_cents,NEW.cancellation_reason_encrypted,NEW.receivable_title_id,NEW.expense_receivable_title_id,NEW.cancellation_txid,NEW.created_by,NEW.created_at)
                       IS DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.status,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                        OLD.service_description,OLD.free_text_encrypted,OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.irrf_calculated,OLD.csll_cents,OLD.contributions_calculated,OLD.csrf_cents,OLD.typed_withheld_cents,OLD.typed_withheld_kind,OLD.iss_cents,OLD.iss_rate_bps,OLD.withholding_rule,
                        OLD.net_cents,OLD.cancellation_reason_encrypted,OLD.receivable_title_id,OLD.expense_receivable_title_id,OLD.cancellation_txid,OLD.created_by,OLD.created_at)
                    THEN RAISE EXCEPTION 'NFS-e data is immutable after it is first recorded'; END IF;
                    RETURN NEW;
                END IF;
                IF TG_OP='UPDATE' AND OLD.status='emitida' AND NEW.status='cancelada'
                   AND COALESCE(current_setting('actaz.invoice_cancel',true),'')='on'
                   AND ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.invoice_number,NEW.issued_on,NEW.due_on,NEW.competence_month,
                       NEW.service_description,NEW.free_text_encrypted,NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.irrf_calculated,NEW.csll_cents,NEW.contributions_calculated,NEW.csrf_cents,NEW.typed_withheld_cents,NEW.typed_withheld_kind,NEW.iss_cents,NEW.iss_rate_bps,NEW.withholding_rule,
                       NEW.net_cents,NEW.nsfe_number,NEW.nsfe_issued_on,NEW.nsfe_xml_encrypted,NEW.receivable_title_id,
                       NEW.expense_receivable_title_id,NEW.created_by,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                       OLD.service_description,OLD.free_text_encrypted,OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.irrf_calculated,OLD.csll_cents,OLD.contributions_calculated,OLD.csrf_cents,OLD.typed_withheld_cents,OLD.typed_withheld_kind,OLD.iss_cents,OLD.iss_rate_bps,OLD.withholding_rule,
                       OLD.net_cents,OLD.nsfe_number,OLD.nsfe_issued_on,OLD.nsfe_xml_encrypted,OLD.receivable_title_id,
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

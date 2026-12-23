//! Withheld CSLL on its own, and one ISS rate for the firm (#473, ADR 0039, ADR 0086).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    keep_csll_apart(tx).await?;
    keep_invoice_csll_immutable(tx).await?;
    match_title_less_csll(tx).await?;
    // It only explained the monthly sum of the old rule. `csrf_cents`, the amount withheld, stays on its invoice.
    tx.query("ALTER TABLE invoices DROP COLUMN csrf_cumulative_cents")
        .statement()
        .await?;
    add_firm_iss_rate(tx).await?;
    merge_iss_rates(tx).await?;
    tx.query("ALTER TABLE contacts ADD COLUMN is_simples_nacional BOOLEAN NULL")
        .statement()
        .await?;
    for sql in [
        "ALTER TABLE firms DROP COLUMN iss_retention_bps",
        "ALTER TABLE firm_nfse_settings DROP COLUMN iss_rate_bps",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

/// Invoices issued until now had their contributions calculated under the old rule, so they keep the default.
async fn keep_csll_apart(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE invoices
            ADD COLUMN csll_cents BIGINT NOT NULL DEFAULT 0 CHECK (csll_cents >= 0),
            ADD COLUMN contributions_calculated BOOLEAN NOT NULL DEFAULT TRUE,
            ADD CONSTRAINT invoices_contributions_calculated
                CHECK (contributions_calculated OR (csll_cents = 0 AND csrf_cents = 0))",
    )
    .statement()
    .await?;
    Ok(())
}

async fn add_firm_iss_rate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE firms
            ADD COLUMN iss_rate_bps INTEGER NULL CHECK (iss_rate_bps BETWEEN 1 AND 500),
            ADD COLUMN iss_withheld BOOLEAN NOT NULL DEFAULT FALSE,
            ADD COLUMN iss_rate_options INTEGER[] NULL",
    )
    .statement()
    .await?;
    Ok(())
}

/// A retention of 0 meant "not withheld", never a rate. Two different rates, or one above 5% (LC 116/2003, art. 8),
/// are kept for a person to choose, and the rate stays empty until then.
pub async fn merge_iss_rates(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "WITH typed AS (
            SELECT f.id, NULLIF(f.iss_retention_bps, 0) AS invoiced, NULLIF(s.iss_rate_bps, 0) AS noted
            FROM firms f LEFT JOIN firm_nfse_settings s ON s.firm_id = f.id
         ), merged AS (
            SELECT id, invoiced, noted, COALESCE(invoiced, noted) AS rate,
                COALESCE(invoiced = noted, TRUE) AS agree FROM typed
         )
         UPDATE firms f SET iss_withheld = m.invoiced IS NOT NULL,
            iss_rate_bps = CASE WHEN m.agree AND m.rate <= 500 THEN m.rate END,
            iss_rate_options = CASE WHEN NOT m.agree THEN ARRAY[m.invoiced, m.noted]
                WHEN m.rate > 500 THEN ARRAY[m.rate] END
         FROM merged m WHERE m.id = f.id",
    )
    .update()
    .await?;
    Ok(())
}

/// `guard_invoice()` as in `2026_12_23_004940`, with the CSLL among the values no later update changes and in both
/// subtotals.
async fn keep_invoice_csll_immutable(tx: &mut Transaction<'_>) -> laravel::Result<()> {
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
                       NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.csll_cents,NEW.contributions_calculated,NEW.csrf_cents,NEW.iss_cents,NEW.iss_rate_bps,NEW.net_cents,
                       NEW.nsfe_number,NEW.nsfe_issued_on,NEW.receivable_title_id,NEW.expense_receivable_title_id,NEW.cancellation_txid,NEW.created_by,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.status,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                       OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.csll_cents,OLD.contributions_calculated,OLD.csrf_cents,OLD.iss_cents,OLD.iss_rate_bps,OLD.net_cents,
                       OLD.nsfe_number,OLD.nsfe_issued_on,OLD.receivable_title_id,OLD.expense_receivable_title_id,OLD.cancellation_txid,OLD.created_by,OLD.created_at)
                THEN RETURN NEW; END IF;
                IF TG_OP='UPDATE' AND OLD.status='rascunho' AND NEW.status='emitida' THEN
                    IF COALESCE(current_setting('actaz.invoice_emit',true),'')<>'on' THEN RAISE EXCEPTION 'invoice emission requires the invoicing service transaction'; END IF;
                    IF ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.competence_month,NEW.created_by,NEW.created_at)
                       IS DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.competence_month,OLD.created_by,OLD.created_at)
                    THEN RAISE EXCEPTION 'invoice identity is immutable'; END IF;
                    IF NEW.receivable_title_id IS NULL AND NEW.gross_cents-NEW.irrf_cents-NEW.csll_cents-NEW.csrf_cents-NEW.iss_cents<>0 THEN
                        RAISE EXCEPTION 'invoice fee subtotal requires its linked fee receivable title';
                    END IF;
                    IF NEW.expense_receivable_title_id IS NULL AND NEW.expense_cents<>0 THEN
                        RAISE EXCEPTION 'invoice expense subtotal requires its linked reimbursement title';
                    END IF;
                    IF NEW.receivable_title_id IS NULL AND NEW.expense_receivable_title_id IS NULL THEN RAISE EXCEPTION 'invoice requires a receivable title'; END IF;
                    IF NEW.net_cents<>NEW.gross_cents+NEW.expense_cents-NEW.irrf_cents-NEW.csll_cents-NEW.csrf_cents-NEW.iss_cents THEN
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
                        NEW.service_description,NEW.free_text_encrypted,NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.csll_cents,NEW.contributions_calculated,NEW.csrf_cents,NEW.iss_cents,NEW.iss_rate_bps,
                        NEW.net_cents,NEW.cancellation_reason_encrypted,NEW.receivable_title_id,NEW.expense_receivable_title_id,NEW.cancellation_txid,NEW.created_by,NEW.created_at)
                       IS DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.status,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                        OLD.service_description,OLD.free_text_encrypted,OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.csll_cents,OLD.contributions_calculated,OLD.csrf_cents,OLD.iss_cents,OLD.iss_rate_bps,
                        OLD.net_cents,OLD.cancellation_reason_encrypted,OLD.receivable_title_id,OLD.expense_receivable_title_id,OLD.cancellation_txid,OLD.created_by,OLD.created_at)
                    THEN RAISE EXCEPTION 'NFS-e data is immutable after it is first recorded'; END IF;
                    RETURN NEW;
                END IF;
                IF TG_OP='UPDATE' AND OLD.status='emitida' AND NEW.status='cancelada'
                   AND COALESCE(current_setting('actaz.invoice_cancel',true),'')='on'
                   AND ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.invoice_number,NEW.issued_on,NEW.due_on,NEW.competence_month,
                       NEW.service_description,NEW.free_text_encrypted,NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.csll_cents,NEW.contributions_calculated,NEW.csrf_cents,NEW.iss_cents,NEW.iss_rate_bps,
                       NEW.net_cents,NEW.nsfe_number,NEW.nsfe_issued_on,NEW.nsfe_xml_encrypted,NEW.receivable_title_id,
                       NEW.expense_receivable_title_id,NEW.created_by,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                       OLD.service_description,OLD.free_text_encrypted,OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.csll_cents,OLD.contributions_calculated,OLD.csrf_cents,OLD.iss_cents,OLD.iss_rate_bps,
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

/// `guard_invoice_expense_receivable()` as in `2026_12_05_000440`: the title of the fee is the fee less every withheld
/// tax, CSLL included.
async fn match_title_less_csll(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE OR REPLACE FUNCTION guard_invoice_expense_receivable() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE fee_title finance_titles%ROWTYPE; expense_title finance_titles%ROWTYPE;
            BEGIN
                IF TG_OP='UPDATE' AND OLD.status='rascunho' AND NEW.status='emitida' THEN
                    IF NEW.receivable_title_id IS NOT NULL THEN
                        SELECT * INTO fee_title FROM finance_titles WHERE firm_id=NEW.firm_id AND id=NEW.receivable_title_id;
                        IF NOT FOUND OR fee_title.kind<>'receber' OR fee_title.amount_cents<>NEW.gross_cents-NEW.irrf_cents-NEW.csll_cents-NEW.csrf_cents-NEW.iss_cents
                           OR NOT EXISTS(SELECT 1 FROM finance_title_links WHERE firm_id=NEW.firm_id AND title_id=NEW.receivable_title_id AND contact_id=NEW.client_contact_id) THEN
                            RAISE EXCEPTION 'invoice fee title does not match its fee subtotal';
                        END IF;
                    ELSIF NEW.gross_cents-NEW.irrf_cents-NEW.csll_cents-NEW.csrf_cents-NEW.iss_cents<>0 THEN
                        RAISE EXCEPTION 'invoice fee subtotal requires a linked fee receivable title';
                    END IF;
                    IF NEW.expense_receivable_title_id IS NOT NULL THEN
                        SELECT * INTO expense_title FROM finance_titles WHERE firm_id=NEW.firm_id AND id=NEW.expense_receivable_title_id;
                        IF NOT FOUND OR expense_title.kind<>'receber' OR expense_title.amount_cents<>NEW.expense_cents
                           OR expense_title.category_id<>(SELECT id FROM finance_categories WHERE firm_id=NEW.firm_id AND code='reembolso_despesas')
                           OR NOT EXISTS(SELECT 1 FROM finance_title_links WHERE firm_id=NEW.firm_id AND title_id=NEW.expense_receivable_title_id AND contact_id=NEW.client_contact_id) THEN
                            RAISE EXCEPTION 'invoice expense title does not match its reimbursement subtotal';
                        END IF;
                    ELSIF NEW.expense_cents<>0 THEN
                        RAISE EXCEPTION 'invoice expense subtotal requires a linked reimbursement title';
                    END IF;
                    IF NEW.net_cents<>NEW.gross_cents+NEW.expense_cents-NEW.irrf_cents-NEW.csll_cents-NEW.csrf_cents-NEW.iss_cents THEN
                        RAISE EXCEPTION 'invoice net amount does not match fee and expense subtotals';
                    END IF;
                END IF;
                RETURN NEW;
            END; $$",
    )
    .statement()
    .await?;
    Ok(())
}

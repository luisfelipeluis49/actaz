//! Hardening for invoice links, immutable client snapshots and atomic cancellation (#45 review).
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE invoices ADD COLUMN receivable_title_id BIGINT",
        "ALTER TABLE invoices ADD COLUMN cancellation_txid BIGINT",
        "ALTER TABLE invoices ADD COLUMN nsfe_xml_encrypted TEXT",
        "ALTER TABLE invoices ADD CONSTRAINT invoices_receivable_title_fk FOREIGN KEY (firm_id,receivable_title_id) REFERENCES finance_titles(firm_id,id) ON DELETE RESTRICT",
        "ALTER TABLE invoices ADD CONSTRAINT invoices_receivable_title_unique UNIQUE (firm_id,receivable_title_id)",
        "ALTER TABLE invoices ADD CONSTRAINT invoices_status_receivable_title_check CHECK ((status='rascunho') = (receivable_title_id IS NULL))",
        "ALTER TABLE invoice_items ADD COLUMN legal_case_id_snapshot BIGINT",
        "ALTER TABLE invoice_items ADD COLUMN case_number_snapshot TEXT",
        "ALTER TABLE invoice_items ADD COLUMN minutes_snapshot INTEGER",
        "ALTER TABLE invoice_items ADD COLUMN worked_on_snapshot DATE",
        "ALTER TABLE invoice_items ADD COLUMN rate_cents_snapshot BIGINT",
        "ALTER TABLE invoice_items ADD COLUMN band_code_snapshot TEXT",
        "ALTER TABLE invoice_items ADD COLUMN member_name_snapshot TEXT",
        "ALTER TABLE invoice_items ADD CONSTRAINT invoice_items_snapshot_minutes_check CHECK (minutes_snapshot IS NULL OR minutes_snapshot BETWEEN 1 AND 1440)",
        "CREATE OR REPLACE FUNCTION finance_title_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE nature TEXT; expected_nature TEXT; category_active BOOLEAN; account_active BOOLEAN;
            BEGIN
                IF TG_OP = 'DELETE' THEN RAISE EXCEPTION 'finance titles are retained'; END IF;
                IF TG_OP = 'INSERT' AND NEW.status IS DISTINCT FROM 'aberto' THEN RAISE EXCEPTION 'new finance titles must start open'; END IF;
                IF TG_OP = 'UPDATE' AND COALESCE(current_setting('actaz.finance_title_description_rotation',true),'') = 'on'
                   AND NEW.description IS DISTINCT FROM OLD.description
                   AND (to_jsonb(NEW) - 'description') = (to_jsonb(OLD) - 'description') THEN RETURN NEW; END IF;
                IF TG_OP = 'UPDATE' AND (NEW.amount_cents,NEW.kind,NEW.firm_id,NEW.category_id) IS DISTINCT FROM
                   (OLD.amount_cents,OLD.kind,OLD.firm_id,OLD.category_id)
                   AND EXISTS (SELECT 1 FROM finance_title_settlements WHERE firm_id=OLD.firm_id AND title_id=OLD.id)
                THEN RAISE EXCEPTION 'settled title fields are immutable'; END IF;
                IF TG_OP='INSERT' THEN
                    SELECT c.nature,c.active INTO nature,category_active FROM finance_categories c WHERE c.firm_id=NEW.firm_id AND c.id=NEW.category_id;
                    expected_nature:=CASE NEW.kind WHEN 'pagar' THEN 'despesa' WHEN 'receber' THEN 'receita' ELSE '' END;
                    IF NOT FOUND OR category_active IS DISTINCT FROM TRUE OR nature<>expected_nature THEN RAISE EXCEPTION 'finance title requires an active compatible category'; END IF;
                    IF NEW.default_account_id IS NOT NULL THEN
                        SELECT active INTO account_active FROM finance_accounts WHERE firm_id=NEW.firm_id AND id=NEW.default_account_id;
                        IF account_active IS DISTINCT FROM TRUE THEN RAISE EXCEPTION 'default account must be active'; END IF;
                    END IF;
                END IF;
                IF TG_OP='UPDATE' AND (NEW.kind IS DISTINCT FROM OLD.kind OR NEW.category_id IS DISTINCT FROM OLD.category_id) THEN
                    SELECT c.nature,c.active INTO nature,category_active FROM finance_categories c WHERE c.firm_id=NEW.firm_id AND c.id=NEW.category_id;
                    expected_nature:=CASE NEW.kind WHEN 'pagar' THEN 'despesa' WHEN 'receber' THEN 'receita' ELSE '' END;
                    IF NOT FOUND OR category_active IS DISTINCT FROM TRUE OR nature<>expected_nature THEN RAISE EXCEPTION 'finance title requires an active compatible category'; END IF;
                END IF;
                IF TG_OP='UPDATE' AND NEW.status IS DISTINCT FROM OLD.status
                   AND COALESCE(current_setting('actaz.finance_title_status',true),'') <> 'on' AND NEW.status <> 'cancelado'
                THEN RAISE EXCEPTION 'title status is derived from settlements'; END IF;
                IF NEW.status='cancelado' AND OLD.status<>'cancelado' THEN
                    IF EXISTS (SELECT 1 FROM invoices i WHERE i.firm_id=OLD.firm_id AND i.receivable_title_id=OLD.id AND i.status<>'cancelada')
                       AND COALESCE(current_setting('actaz.invoice_cancel',true),'') <> 'on'
                    THEN RAISE EXCEPTION 'cancele pela fatura'; END IF;
                    IF EXISTS (SELECT 1 FROM finance_title_settlements WHERE firm_id=OLD.firm_id AND title_id=OLD.id AND reversed_by_entry_id IS NULL)
                    THEN RAISE EXCEPTION 'titles with active settlements cannot be cancelled'; END IF;
                END IF;
                RETURN NEW;
            END; $$",
        "CREATE OR REPLACE FUNCTION guard_invoice_item() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE old_status TEXT; new_status TEXT; stored_cancellation_txid BIGINT;
            BEGIN
                IF TG_OP IN ('UPDATE','DELETE') THEN
                    SELECT status INTO old_status FROM invoices WHERE firm_id=OLD.firm_id AND id=OLD.invoice_id FOR UPDATE;
                    IF NOT FOUND THEN RAISE EXCEPTION 'invoice does not exist'; END IF;
                ELSE
                    old_status := 'rascunho';
                END IF;
                IF TG_OP='DELETE' THEN
                    IF old_status<>'rascunho' THEN RAISE EXCEPTION 'issued invoice items are immutable'; END IF;
                    RETURN OLD;
                END IF;
                SELECT i.status,i.cancellation_txid INTO new_status,stored_cancellation_txid FROM invoices i WHERE i.firm_id=NEW.firm_id AND i.id=NEW.invoice_id FOR UPDATE;
                IF NOT FOUND THEN RAISE EXCEPTION 'invoice does not exist'; END IF;
                IF TG_OP='UPDATE' AND old_status IN ('emitida','cancelada')
                   AND COALESCE(current_setting('actaz.invoice_key_rotation',true),'')='on'
                   AND ROW(NEW.id,NEW.firm_id,NEW.invoice_id,NEW.kind,NEW.time_entry_id,NEW.quantity_minutes,NEW.amount_cents,
                       NEW.billing_mode_snapshot,NEW.mask_rates_snapshot,NEW.reservation_active,NEW.legal_case_id_snapshot,
                       NEW.case_number_snapshot,NEW.minutes_snapshot,NEW.worked_on_snapshot,NEW.rate_cents_snapshot,
                       NEW.band_code_snapshot,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.invoice_id,OLD.kind,OLD.time_entry_id,OLD.quantity_minutes,OLD.amount_cents,
                       OLD.billing_mode_snapshot,OLD.mask_rates_snapshot,OLD.reservation_active,OLD.legal_case_id_snapshot,
                       OLD.case_number_snapshot,OLD.minutes_snapshot,OLD.worked_on_snapshot,OLD.rate_cents_snapshot,
                       OLD.band_code_snapshot,OLD.created_at)
                   AND (NEW.description IS DISTINCT FROM OLD.description OR NEW.member_name_snapshot IS DISTINCT FROM OLD.member_name_snapshot)
                THEN RETURN NEW; END IF;
                IF TG_OP='UPDATE' AND new_status='cancelada' AND old_status IN ('emitida','cancelada')
                   AND COALESCE(current_setting('actaz.invoice_cancel',true),'')='on'
                   AND stored_cancellation_txid=txid_current()
                   AND ROW(NEW.id,NEW.firm_id,NEW.invoice_id,NEW.kind,NEW.time_entry_id,NEW.description,NEW.quantity_minutes,
                       NEW.amount_cents,NEW.billing_mode_snapshot,NEW.mask_rates_snapshot,NEW.legal_case_id_snapshot,
                       NEW.case_number_snapshot,NEW.minutes_snapshot,NEW.worked_on_snapshot,NEW.rate_cents_snapshot,
                       NEW.band_code_snapshot,NEW.member_name_snapshot,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.invoice_id,OLD.kind,OLD.time_entry_id,OLD.description,OLD.quantity_minutes,
                       OLD.amount_cents,OLD.billing_mode_snapshot,OLD.mask_rates_snapshot,OLD.legal_case_id_snapshot,
                       OLD.case_number_snapshot,OLD.minutes_snapshot,OLD.worked_on_snapshot,OLD.rate_cents_snapshot,
                       OLD.band_code_snapshot,OLD.member_name_snapshot,OLD.created_at)
                   AND OLD.reservation_active AND NOT NEW.reservation_active THEN RETURN NEW; END IF;
                IF old_status IS DISTINCT FROM 'rascunho' OR new_status IS DISTINCT FROM 'rascunho' THEN
                    RAISE EXCEPTION 'issued invoice items are immutable';
                END IF;
                IF NEW.reservation_active AND (TG_OP='INSERT' OR NOT OLD.reservation_active OR OLD.time_entry_id IS DISTINCT FROM NEW.time_entry_id
                   OR OLD.invoice_id IS DISTINCT FROM NEW.invoice_id) AND
                   (NEW.kind<>'tempo' OR NOT EXISTS (
                     SELECT 1 FROM time_entries te JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id
                     WHERE te.firm_id=NEW.firm_id AND te.id=NEW.time_entry_id AND te.status='aprovado' AND te.billable
                       AND te.invoice_id IS NULL AND lc.contact_id=(SELECT client_contact_id FROM invoices WHERE firm_id=NEW.firm_id AND id=NEW.invoice_id)
                       AND NEW.quantity_minutes=te.minutes AND NEW.amount_cents=trunc((te.rate_cents_snapshot::numeric*te.minutes+30)/60)::bigint))
                THEN RAISE EXCEPTION 'invoice item must reserve an approved billable entry for the invoice client'; END IF;
                IF NEW.kind='manual' AND NEW.amount_cents<=0 THEN RAISE EXCEPTION 'manual invoice items must be positive'; END IF;
                RETURN NEW;
            END; $$",
        "CREATE OR REPLACE FUNCTION guard_invoice() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE stored_title finance_titles%ROWTYPE; old_has_nsfe BOOLEAN;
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
                     OR NEW.nsfe_xml_encrypted IS DISTINCT FROM OLD.nsfe_xml_encrypted)
                   AND ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.status,NEW.invoice_number,NEW.issued_on,NEW.due_on,NEW.competence_month,
                       NEW.public_body_payer,NEW.gross_cents,NEW.irrf_cents,NEW.csrf_cents,NEW.iss_cents,NEW.net_cents,NEW.csrf_cumulative_cents,
                       NEW.nsfe_number,NEW.nsfe_issued_on,NEW.cancellation_reason,NEW.receivable_title_id,NEW.cancellation_txid,NEW.created_by,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.status,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                       OLD.public_body_payer,OLD.gross_cents,OLD.irrf_cents,OLD.csrf_cents,OLD.iss_cents,OLD.net_cents,OLD.csrf_cumulative_cents,
                       OLD.nsfe_number,OLD.nsfe_issued_on,OLD.cancellation_reason,OLD.receivable_title_id,OLD.cancellation_txid,OLD.created_by,OLD.created_at)
                THEN RETURN NEW; END IF;
                IF TG_OP='UPDATE' AND OLD.status='rascunho' AND NEW.status='emitida' THEN
                    IF COALESCE(current_setting('actaz.invoice_emit',true),'')<>'on' THEN RAISE EXCEPTION 'invoice emission requires the invoicing service transaction'; END IF;
                    IF ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.competence_month,NEW.created_by,NEW.created_at)
                       IS DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.competence_month,OLD.created_by,OLD.created_at)
                    THEN RAISE EXCEPTION 'invoice identity is immutable'; END IF;
                    SELECT * INTO stored_title FROM finance_titles WHERE firm_id=NEW.firm_id AND id=NEW.receivable_title_id;
                    IF NEW.receivable_title_id IS NULL OR NOT FOUND OR stored_title.kind<>'receber' OR stored_title.amount_cents<>NEW.net_cents
                       OR NOT EXISTS (SELECT 1 FROM finance_title_links WHERE firm_id=NEW.firm_id AND title_id=NEW.receivable_title_id AND contact_id=NEW.client_contact_id)
                    THEN RAISE EXCEPTION 'invoice emission requires its linked net receivable title'; END IF;
                    IF EXISTS (SELECT 1 FROM invoice_items WHERE firm_id=NEW.firm_id AND invoice_id=NEW.id AND kind='tempo'
                       AND (minutes_snapshot IS NULL OR worked_on_snapshot IS NULL OR rate_cents_snapshot IS NULL OR band_code_snapshot IS NULL))
                    THEN RAISE EXCEPTION 'time invoice items require immutable issue snapshots'; END IF;
                    RETURN NEW;
                END IF;
                IF TG_OP='UPDATE' AND OLD.status IN ('emitida','cancelada') AND NEW.status=OLD.status
                   AND ROW(NEW.nsfe_number,NEW.nsfe_issued_on,NEW.nsfe_xml_encrypted) IS DISTINCT FROM ROW(OLD.nsfe_number,OLD.nsfe_issued_on,OLD.nsfe_xml_encrypted) THEN
                    old_has_nsfe:=OLD.nsfe_number IS NOT NULL OR OLD.nsfe_issued_on IS NOT NULL OR OLD.nsfe_xml_encrypted IS NOT NULL;
                    IF old_has_nsfe OR (NEW.nsfe_number IS NULL)<>(NEW.nsfe_issued_on IS NULL)
                       OR ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.status,NEW.invoice_number,NEW.issued_on,NEW.due_on,NEW.competence_month,
                        NEW.service_description,NEW.free_text_encrypted,NEW.public_body_payer,NEW.gross_cents,NEW.irrf_cents,NEW.csrf_cents,NEW.iss_cents,
                        NEW.net_cents,NEW.csrf_cumulative_cents,NEW.cancellation_reason,NEW.receivable_title_id,NEW.cancellation_txid,NEW.created_by,NEW.created_at)
                       IS DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.status,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                        OLD.service_description,OLD.free_text_encrypted,OLD.public_body_payer,OLD.gross_cents,OLD.irrf_cents,OLD.csrf_cents,OLD.iss_cents,
                        OLD.net_cents,OLD.csrf_cumulative_cents,OLD.cancellation_reason,OLD.receivable_title_id,OLD.cancellation_txid,OLD.created_by,OLD.created_at)
                    THEN RAISE EXCEPTION 'NFS-e data is immutable after it is first recorded'; END IF;
                    RETURN NEW;
                END IF;
                IF TG_OP='UPDATE' AND OLD.status='emitida' AND NEW.status='cancelada'
                   AND COALESCE(current_setting('actaz.invoice_cancel',true),'')='on'
                   AND ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.invoice_number,NEW.issued_on,NEW.due_on,NEW.competence_month,
                       NEW.service_description,NEW.free_text_encrypted,NEW.public_body_payer,NEW.gross_cents,NEW.irrf_cents,NEW.csrf_cents,NEW.iss_cents,
                       NEW.net_cents,NEW.csrf_cumulative_cents,NEW.nsfe_number,NEW.nsfe_issued_on,NEW.nsfe_xml_encrypted,NEW.created_by,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                       OLD.service_description,OLD.free_text_encrypted,OLD.public_body_payer,OLD.gross_cents,OLD.irrf_cents,OLD.csrf_cents,OLD.iss_cents,
                       OLD.net_cents,OLD.csrf_cumulative_cents,OLD.nsfe_number,OLD.nsfe_issued_on,OLD.nsfe_xml_encrypted,OLD.created_by,OLD.created_at)
                THEN
                    NEW.cancellation_txid:=txid_current();
                    IF NEW.cancellation_reason IS NULL OR length(btrim(NEW.cancellation_reason)) NOT BETWEEN 1 AND 160 THEN RAISE EXCEPTION 'cancellation reason is required'; END IF;
                    IF EXISTS (SELECT 1 FROM finance_title_settlements WHERE firm_id=OLD.firm_id AND title_id=OLD.receivable_title_id AND reversed_by_entry_id IS NULL)
                       OR NOT EXISTS (SELECT 1 FROM finance_titles WHERE firm_id=OLD.firm_id AND id=OLD.receivable_title_id AND status='cancelado'
                           AND cancellation_reason=NEW.cancellation_reason)
                    THEN RAISE EXCEPTION 'invoice cancellation requires an unsettled cancelled receivable title'; END IF;
                    RETURN NEW;
                END IF;
                RAISE EXCEPTION 'invoice state is immutable';
            END; $$",
        "CREATE OR REPLACE FUNCTION guard_invoice_time_entry() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE target invoices%ROWTYPE;
            BEGIN
                IF TG_OP='UPDATE' AND NEW.invoice_id IS DISTINCT FROM OLD.invoice_id THEN
                    IF NEW.invoice_id IS NOT NULL THEN
                        SELECT * INTO target FROM invoices WHERE firm_id=NEW.firm_id AND id=NEW.invoice_id;
                        IF target.status<>'rascunho' OR NEW.status<>'aprovado' OR NOT EXISTS (SELECT 1 FROM invoice_items WHERE firm_id=NEW.firm_id AND invoice_id=NEW.invoice_id AND time_entry_id=NEW.id AND reservation_active)
                        THEN RAISE EXCEPTION 'time entry reservation requires a draft invoice item'; END IF;
                    ELSIF OLD.invoice_id IS NOT NULL THEN
                        SELECT * INTO target FROM invoices WHERE firm_id=OLD.firm_id AND id=OLD.invoice_id;
                        IF NOT ((target.status='cancelada' AND target.cancellation_txid=txid_current()
                            AND COALESCE(current_setting('actaz.invoice_cancel',true),'')='on') OR
                            (target.status='rascunho' AND COALESCE(current_setting('actaz.invoice_draft_release',true),'')='on'))
                        THEN RAISE EXCEPTION 'time entry invoice link can only clear during draft release or same-transaction cancellation'; END IF;
                    END IF;
                END IF;
                RETURN NEW;
            END; $$",
        "CREATE OR REPLACE FUNCTION guard_billed_time_entry() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF OLD.status='faturado' THEN
                    IF TG_OP='DELETE' OR NOT (
                        (COALESCE(current_setting('actaz.invoice_cancel',true),'')='on' AND NEW.status='aprovado' AND NEW.invoice_id IS NULL
                          AND OLD.invoice_id IS NOT NULL AND EXISTS (SELECT 1 FROM invoices WHERE firm_id=OLD.firm_id AND id=OLD.invoice_id
                              AND status='cancelada' AND cancellation_txid=txid_current())
                          AND ROW(NEW.id,NEW.firm_id,NEW.membership_id,NEW.legal_case_id,NEW.worked_on,NEW.minutes,NEW.description,NEW.billable,NEW.rate_cents_snapshot,NEW.band_code_snapshot,NEW.created_at,NEW.updated_at)
                              IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.membership_id,OLD.legal_case_id,OLD.worked_on,OLD.minutes,OLD.description,OLD.billable,OLD.rate_cents_snapshot,OLD.band_code_snapshot,OLD.created_at,OLD.updated_at)) OR
                        (COALESCE(current_setting('actaz.timesheets_key_rotation',true),'')='on' AND NEW.description IS DISTINCT FROM OLD.description
                          AND ROW(NEW.id,NEW.firm_id,NEW.membership_id,NEW.legal_case_id,NEW.worked_on,NEW.minutes,NEW.billable,NEW.status,NEW.rate_cents_snapshot,NEW.band_code_snapshot,NEW.invoice_id,NEW.created_at,NEW.updated_at)
                              IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.membership_id,OLD.legal_case_id,OLD.worked_on,OLD.minutes,OLD.billable,OLD.status,OLD.rate_cents_snapshot,OLD.band_code_snapshot,OLD.invoice_id,OLD.created_at,OLD.updated_at))
                    ) THEN RAISE EXCEPTION 'billed time entries are immutable'; END IF;
                END IF;
                IF TG_OP='DELETE' AND OLD.status NOT IN ('rascunho','enviado') THEN RAISE EXCEPTION 'only draft or submitted time entries may be deleted'; END IF;
                IF TG_OP='DELETE' THEN RETURN OLD; END IF;
                RETURN NEW;
            END; $$",
        "CREATE OR REPLACE FUNCTION guard_time_entry_transition() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP='UPDATE' AND OLD.status IS DISTINCT FROM NEW.status AND NOT (
                    (OLD.status='rascunho' AND NEW.status='enviado') OR (OLD.status='enviado' AND NEW.status='aprovado') OR
                    (OLD.status='aprovado' AND NEW.status='enviado') OR (OLD.status='aprovado' AND NEW.status='faturado') OR
                    (OLD.status='faturado' AND NEW.status='aprovado' AND COALESCE(current_setting('actaz.invoice_cancel',true),'')='on'
                       AND NEW.invoice_id IS NULL AND OLD.invoice_id IS NOT NULL AND EXISTS (SELECT 1 FROM invoices i WHERE i.firm_id=OLD.firm_id AND i.id=OLD.invoice_id AND i.status='cancelada' AND i.cancellation_txid=txid_current()))
                ) THEN RAISE EXCEPTION 'invalid time entry status transition'; END IF;
                IF OLD.invoice_id IS NOT NULL AND OLD.status='aprovado' AND NEW.status IS DISTINCT FROM OLD.status AND NEW.status<>'faturado'
                THEN RAISE EXCEPTION 'reserved time entries cannot leave approved status'; END IF;
                IF OLD.status='aprovado' AND NEW.status='faturado' AND NOT EXISTS (
                    SELECT 1 FROM invoices i JOIN invoice_items ii ON ii.firm_id=i.firm_id AND ii.invoice_id=i.id
                    WHERE i.firm_id=NEW.firm_id AND i.id=NEW.invoice_id AND i.status='emitida' AND ii.time_entry_id=NEW.id AND ii.reservation_active)
                THEN RAISE EXCEPTION 'billing requires an emitted invoice item'; END IF;
                IF OLD.status IN ('aprovado','faturado') AND NOT (COALESCE(current_setting('actaz.timesheets_key_rotation',true),'')='on'
                    AND ROW(NEW.id,NEW.firm_id,NEW.membership_id,NEW.legal_case_id,NEW.worked_on,NEW.minutes,NEW.billable,NEW.status,NEW.rate_cents_snapshot,NEW.band_code_snapshot,NEW.invoice_id,NEW.created_at,NEW.updated_at)
                      IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.membership_id,OLD.legal_case_id,OLD.worked_on,OLD.minutes,OLD.billable,OLD.status,OLD.rate_cents_snapshot,OLD.band_code_snapshot,OLD.invoice_id,OLD.created_at,OLD.updated_at))
                   AND (NEW.minutes IS DISTINCT FROM OLD.minutes OR NEW.worked_on IS DISTINCT FROM OLD.worked_on OR NEW.description IS DISTINCT FROM OLD.description OR NEW.billable IS DISTINCT FROM OLD.billable OR NEW.legal_case_id IS DISTINCT FROM OLD.legal_case_id OR NEW.membership_id IS DISTINCT FROM OLD.membership_id)
                THEN RAISE EXCEPTION 'approved time entries are immutable'; END IF;
                IF OLD.status IN ('aprovado','faturado') AND (NEW.rate_cents_snapshot IS DISTINCT FROM OLD.rate_cents_snapshot OR NEW.band_code_snapshot IS DISTINCT FROM OLD.band_code_snapshot)
                   AND NOT (OLD.status='aprovado' AND NEW.status='enviado' AND NEW.rate_cents_snapshot IS NULL AND NEW.band_code_snapshot IS NULL AND OLD.invoice_id IS NULL AND NEW.invoice_id IS NULL)
                THEN RAISE EXCEPTION 'approved rate snapshots are immutable'; END IF;
                RETURN NEW;
            END; $$",
        "CREATE OR REPLACE FUNCTION release_invoice_entries_after_cancellation() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF OLD.status='emitida' AND NEW.status='cancelada' THEN
                    PERFORM set_config('actaz.invoice_cancel','on',true);
                    UPDATE invoice_items SET reservation_active=FALSE WHERE firm_id=NEW.firm_id AND invoice_id=NEW.id AND reservation_active;
                    UPDATE time_entries SET status='aprovado',invoice_id=NULL WHERE firm_id=NEW.firm_id AND invoice_id=NEW.id AND status='faturado';
                END IF;
                RETURN NEW;
            END; $$",
        "CREATE TRIGGER invoice_cancel_releases_entries AFTER UPDATE OF status ON invoices FOR EACH ROW EXECUTE FUNCTION release_invoice_entries_after_cancellation()",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

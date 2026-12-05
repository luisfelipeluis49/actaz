//! Reimbursable case expenses on consolidated invoices (#145).
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE invoices ADD COLUMN expense_cents BIGINT NOT NULL DEFAULT 0 CHECK (expense_cents >= 0)",
        "ALTER TABLE invoices ADD COLUMN expense_receivable_title_id BIGINT",
        "ALTER TABLE invoices DROP CONSTRAINT invoices_status_receivable_title_check",
        "ALTER TABLE invoices ADD CONSTRAINT invoices_expense_receivable_title_fk FOREIGN KEY (firm_id,expense_receivable_title_id) REFERENCES finance_titles(firm_id,id) ON DELETE RESTRICT",
        "ALTER TABLE invoices ADD CONSTRAINT invoices_expense_receivable_title_unique UNIQUE (firm_id,expense_receivable_title_id)",
        "ALTER TABLE invoices ADD CONSTRAINT invoices_status_receivable_titles_check CHECK (
            (status='rascunho' AND receivable_title_id IS NULL AND expense_receivable_title_id IS NULL) OR
            (status IN ('emitida','cancelada') AND (receivable_title_id IS NOT NULL OR expense_receivable_title_id IS NOT NULL)))",
        "ALTER TABLE case_expenses ADD COLUMN invoice_id BIGINT",
        "ALTER TABLE case_expenses ADD CONSTRAINT case_expenses_invoice_fk FOREIGN KEY (firm_id,invoice_id) REFERENCES invoices(firm_id,id) ON DELETE RESTRICT",
        "CREATE INDEX case_expenses_invoice ON case_expenses (firm_id,invoice_id) WHERE invoice_id IS NOT NULL",
        "ALTER TABLE invoice_items ADD COLUMN case_expense_id BIGINT",
        "ALTER TABLE invoice_items ADD CONSTRAINT invoice_items_case_expense_fk FOREIGN KEY (firm_id,case_expense_id) REFERENCES case_expenses(firm_id,id) ON DELETE RESTRICT",
        "ALTER TABLE invoice_items DROP CONSTRAINT invoice_items_kind_check",
        "ALTER TABLE invoice_items ADD CONSTRAINT invoice_items_kind_check CHECK (kind IN ('tempo','manual','despesa'))",
        "ALTER TABLE invoice_items DROP CONSTRAINT invoice_items_check",
        "ALTER TABLE invoice_items ADD CONSTRAINT invoice_items_source_check CHECK (
            (kind='tempo' AND time_entry_id IS NOT NULL AND case_expense_id IS NULL AND quantity_minutes IS NOT NULL) OR
            (kind='manual' AND time_entry_id IS NULL AND case_expense_id IS NULL AND quantity_minutes IS NULL AND reservation_active=FALSE AND amount_cents > 0) OR
            (kind='despesa' AND time_entry_id IS NULL AND case_expense_id IS NOT NULL AND quantity_minutes IS NULL AND reservation_active=FALSE AND amount_cents > 0))",
        "ALTER TABLE invoice_items ADD CONSTRAINT invoice_items_expense_per_invoice_unique UNIQUE (firm_id,invoice_id,case_expense_id)",
        "CREATE FUNCTION guard_case_expense_title_invoice_reservation() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NEW.active THEN
                    PERFORM 1 FROM case_expenses WHERE firm_id=NEW.firm_id AND id=NEW.expense_id FOR UPDATE;
                    IF EXISTS (SELECT 1 FROM case_expenses e WHERE e.firm_id=NEW.firm_id AND e.id=NEW.expense_id AND e.invoice_id IS NOT NULL
                        AND NOT EXISTS (SELECT 1 FROM invoices i JOIN invoice_items ii ON ii.firm_id=i.firm_id AND ii.invoice_id=i.id
                            WHERE i.firm_id=e.firm_id AND i.id=e.invoice_id AND i.status='emitida'
                              AND i.expense_receivable_title_id=NEW.title_id AND ii.kind='despesa' AND ii.case_expense_id=e.id)) THEN
                        RAISE EXCEPTION 'expense is reserved by an invoice';
                    END IF;
                END IF;
                RETURN NEW;
            END; $$",
        "CREATE TRIGGER case_expense_title_invoice_reservation BEFORE INSERT OR UPDATE OF active ON case_expense_title_links
            FOR EACH ROW EXECUTE FUNCTION guard_case_expense_title_invoice_reservation()",
        "CREATE FUNCTION guard_invoice_expense_item() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE invoice_status TEXT;
            BEGIN
                IF TG_OP='DELETE' THEN RETURN OLD; END IF;
                IF NEW.kind<>'despesa' THEN RETURN NEW; END IF;
                SELECT status INTO invoice_status FROM invoices WHERE firm_id=NEW.firm_id AND id=NEW.invoice_id FOR UPDATE;
                IF TG_OP='UPDATE' AND invoice_status IN ('emitida','cancelada')
                   AND COALESCE(current_setting('actaz.invoice_key_rotation',true),'')='on'
                   AND ROW(NEW.id,NEW.firm_id,NEW.invoice_id,NEW.kind,NEW.time_entry_id,NEW.case_expense_id,NEW.quantity_minutes,NEW.amount_cents,
                       NEW.billing_mode_snapshot,NEW.mask_rates_snapshot,NEW.reservation_active,NEW.legal_case_id_snapshot,NEW.case_number_snapshot,
                       NEW.minutes_snapshot,NEW.worked_on_snapshot,NEW.rate_cents_snapshot,NEW.band_code_snapshot,NEW.member_name_snapshot,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.invoice_id,OLD.kind,OLD.time_entry_id,OLD.case_expense_id,OLD.quantity_minutes,OLD.amount_cents,
                       OLD.billing_mode_snapshot,OLD.mask_rates_snapshot,OLD.reservation_active,OLD.legal_case_id_snapshot,OLD.case_number_snapshot,
                       OLD.minutes_snapshot,OLD.worked_on_snapshot,OLD.rate_cents_snapshot,OLD.band_code_snapshot,OLD.member_name_snapshot,OLD.created_at)
                   AND NEW.description IS DISTINCT FROM OLD.description THEN RETURN NEW; END IF;
                IF NOT FOUND OR invoice_status<>'rascunho' THEN RAISE EXCEPTION 'expense invoice items require a draft invoice'; END IF;
                PERFORM 1 FROM case_expenses WHERE firm_id=NEW.firm_id AND id=NEW.case_expense_id FOR UPDATE;
                IF NOT EXISTS (
                    SELECT 1 FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
                    WHERE e.firm_id=NEW.firm_id AND e.id=NEW.case_expense_id AND e.invoice_id=NEW.invoice_id
                      AND e.status='registrada' AND e.reimbursable AND e.funding_state='adiantada_escritorio_pendente'
                      AND lc.contact_id=(SELECT client_contact_id FROM invoices WHERE firm_id=NEW.firm_id AND id=NEW.invoice_id)
                      AND NEW.amount_cents=case_expense_outstanding_cents(e.firm_id,e.id)
                      AND EXISTS (SELECT 1 FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)
                      AND NOT EXISTS (SELECT 1 FROM case_expense_title_links l WHERE l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active)) THEN
                    RAISE EXCEPTION 'invoice expense item must match an eligible reimbursable expense';
                END IF;
                RETURN NEW;
            END; $$",
        "CREATE TRIGGER invoice_expense_item_guard BEFORE INSERT OR UPDATE ON invoice_items
            FOR EACH ROW EXECUTE FUNCTION guard_invoice_expense_item()",
        "CREATE FUNCTION release_case_expense_invoice_reservations() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF OLD.status='emitida' AND NEW.status='cancelada' THEN
                    PERFORM set_config('actaz.case_expense_invoice','on',true);
                    UPDATE case_expenses SET invoice_id=NULL WHERE firm_id=NEW.firm_id AND invoice_id=NEW.id;
                    PERFORM set_config('actaz.case_expense_invoice','off',true);
                END IF;
                RETURN NEW;
            END; $$",
        "CREATE TRIGGER invoice_cancel_releases_case_expenses AFTER UPDATE OF status ON invoices
            FOR EACH ROW EXECUTE FUNCTION release_case_expense_invoice_reservations()",
        "CREATE FUNCTION release_case_expense_invoice_item() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF OLD.kind='despesa' THEN
                    PERFORM set_config('actaz.case_expense_invoice','on',true);
                    UPDATE case_expenses SET invoice_id=NULL WHERE firm_id=OLD.firm_id AND id=OLD.case_expense_id AND invoice_id=OLD.invoice_id;
                    PERFORM set_config('actaz.case_expense_invoice','off',true);
                END IF;
                RETURN OLD;
            END; $$",
        "CREATE TRIGGER invoice_item_delete_releases_case_expense AFTER DELETE ON invoice_items
            FOR EACH ROW EXECUTE FUNCTION release_case_expense_invoice_item()",
        "CREATE FUNCTION assert_case_expense_invoice_reservation(p_firm_id BIGINT,p_expense_id BIGINT) RETURNS void LANGUAGE plpgsql AS $$
            DECLARE reserved_invoice_id BIGINT; live_line_count BIGINT; live_invoice_id BIGINT;
            BEGIN
                SELECT invoice_id INTO reserved_invoice_id FROM case_expenses WHERE firm_id=p_firm_id AND id=p_expense_id;
                IF NOT FOUND THEN RETURN; END IF;
                SELECT count(*),min(ii.invoice_id) INTO live_line_count,live_invoice_id
                    FROM invoice_items ii JOIN invoices i ON i.firm_id=ii.firm_id AND i.id=ii.invoice_id
                    WHERE ii.firm_id=p_firm_id AND ii.case_expense_id=p_expense_id
                      AND ii.kind='despesa' AND i.status IN ('rascunho','emitida');
                IF (reserved_invoice_id IS NULL AND live_line_count<>0)
                   OR (reserved_invoice_id IS NOT NULL AND (live_line_count<>1 OR live_invoice_id IS DISTINCT FROM reserved_invoice_id)) THEN
                    RAISE EXCEPTION 'invoice expense reservation and live line must agree';
                END IF;
            END; $$",
        "CREATE FUNCTION check_case_expense_reservation_from_expense() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                PERFORM assert_case_expense_invoice_reservation(NEW.firm_id,NEW.id);
                RETURN NULL;
            END; $$",
        "CREATE CONSTRAINT TRIGGER case_expense_reservation_agreement AFTER INSERT OR UPDATE ON case_expenses
            DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_case_expense_reservation_from_expense()",
        "CREATE FUNCTION check_case_expense_reservation_from_item() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP='DELETE' THEN
                    IF OLD.case_expense_id IS NOT NULL THEN
                        PERFORM assert_case_expense_invoice_reservation(OLD.firm_id,OLD.case_expense_id);
                    END IF;
                    RETURN NULL;
                END IF;
                IF TG_OP='UPDATE' AND OLD.case_expense_id IS NOT NULL THEN
                    PERFORM assert_case_expense_invoice_reservation(OLD.firm_id,OLD.case_expense_id);
                END IF;
                IF NEW.case_expense_id IS NOT NULL AND (TG_OP='INSERT' OR NEW.case_expense_id IS DISTINCT FROM OLD.case_expense_id OR NEW.invoice_id IS DISTINCT FROM OLD.invoice_id) THEN
                    PERFORM assert_case_expense_invoice_reservation(NEW.firm_id,NEW.case_expense_id);
                END IF;
                RETURN NULL;
            END; $$",
        "CREATE CONSTRAINT TRIGGER invoice_item_reservation_agreement AFTER INSERT OR UPDATE OR DELETE ON invoice_items
            DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_case_expense_reservation_from_item()",
        "CREATE OR REPLACE FUNCTION case_expense_receipts_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE current_status TEXT; invoice_id BIGINT; paid_on_value DATE; proceeding_open BOOLEAN; fresh_correction BOOLEAN; retention_elapsed BOOLEAN;
            BEGIN
                IF TG_OP = 'DELETE' THEN
                    SELECT status,case_expenses.invoice_id,paid_on INTO current_status,invoice_id,paid_on_value FROM case_expenses
                    WHERE firm_id = OLD.firm_id AND id = OLD.expense_id;
                    SELECT finance_tax_proceeding_open INTO proceeding_open FROM firms WHERE id=OLD.firm_id FOR SHARE;
                    fresh_correction := current_status='registrada' AND invoice_id IS NULL AND paid_on_value IS NULL
                       AND (OLD.created_at AT TIME ZONE 'America/Sao_Paulo') > (now() AT TIME ZONE 'America/Sao_Paulo')-interval '24 hours'
                       AND NOT EXISTS (SELECT 1 FROM case_expense_payment_links WHERE firm_id=OLD.firm_id AND expense_id=OLD.expense_id)
                       AND NOT EXISTS (SELECT 1 FROM case_expense_title_links WHERE firm_id=OLD.firm_id AND expense_id=OLD.expense_id)
                       AND NOT EXISTS (SELECT 1 FROM case_expense_opponent_reimbursements WHERE firm_id=OLD.firm_id AND expense_id=OLD.expense_id)
                       AND NOT EXISTS (SELECT 1 FROM case_expense_settlement_allocations WHERE firm_id=OLD.firm_id AND expense_id=OLD.expense_id);
                    retention_elapsed := (now() AT TIME ZONE 'America/Sao_Paulo')::date >
                        (make_date(EXTRACT(YEAR FROM (OLD.created_at AT TIME ZONE 'America/Sao_Paulo'))::int+6,1,1)-1);
                    IF invoice_id IS NOT NULL OR proceeding_open IS TRUE OR NOT (fresh_correction OR retention_elapsed) THEN
                        RAISE EXCEPTION 'receipt is protected by its retention period or an invoice reservation';
                    END IF;
                    RETURN OLD;
                END IF;
                IF current_setting('actaz.case_expense_key_rotation', true) = 'on'
                   AND (to_jsonb(NEW) - 'original_name_encrypted' - 'data_key_encrypted') =
                       (to_jsonb(OLD) - 'original_name_encrypted' - 'data_key_encrypted') THEN
                    RETURN NEW;
                END IF;
                RAISE EXCEPTION 'expense receipt metadata is immutable';
            END; $$",
        "CREATE OR REPLACE FUNCTION case_expenses_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP = 'DELETE' THEN RAISE EXCEPTION 'case expenses cannot be deleted'; END IF;
                IF current_setting('actaz.case_expense_key_rotation', true) = 'on'
                   AND (to_jsonb(NEW) - 'description_encrypted' - 'supplier_encrypted' - 'cancellation_reason_encrypted' - 'updated_at') =
                       (to_jsonb(OLD) - 'description_encrypted' - 'supplier_encrypted' - 'cancellation_reason_encrypted' - 'updated_at') THEN
                    RETURN NEW;
                END IF;
                IF current_setting('actaz.case_expense_invoice',true)='on'
                   AND NEW.invoice_id IS DISTINCT FROM OLD.invoice_id
                   AND (to_jsonb(NEW) - 'invoice_id')=(to_jsonb(OLD) - 'invoice_id') THEN
                    IF OLD.invoice_id IS NOT NULL AND NEW.invoice_id IS NOT NULL THEN
                        RAISE EXCEPTION 'invoice expense reservations cannot move between invoices';
                    END IF;
                    IF NEW.invoice_id IS NOT NULL AND NOT EXISTS (
                        SELECT 1 FROM invoices i JOIN case_expenses e ON e.firm_id=i.firm_id
                        JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
                        WHERE i.firm_id=NEW.firm_id AND i.id=NEW.invoice_id AND i.status='rascunho'
                          AND e.id=NEW.id AND lc.contact_id=i.client_contact_id
                          AND e.status='registrada' AND e.reimbursable AND e.funding_state='adiantada_escritorio_pendente'
                          AND EXISTS (SELECT 1 FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)
                          AND NOT EXISTS (SELECT 1 FROM case_expense_title_links l WHERE l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active)) THEN
                        RAISE EXCEPTION 'invoice expense reservation requires an eligible reimbursable expense';
                    END IF;
                    IF NEW.invoice_id IS NULL AND OLD.invoice_id IS NOT NULL AND
                       NOT EXISTS (SELECT 1 FROM invoices i WHERE i.firm_id=OLD.firm_id AND i.id=OLD.invoice_id
                           AND (i.status='rascunho' OR (i.status='cancelada' AND current_setting('actaz.invoice_cancel',true)='on'))) THEN
                        RAISE EXCEPTION 'invoice expense reservation can only be released from a draft or canceled invoice';
                    END IF;
                    RETURN NEW;
                END IF;
                IF OLD.invoice_id IS NOT NULL THEN
                    IF current_setting('actaz.case_expense_state',true)='on'
                       AND (to_jsonb(NEW) - 'status' - 'funding_state' - 'updated_at')=(to_jsonb(OLD) - 'status' - 'funding_state' - 'updated_at') THEN
                        RETURN NEW;
                    END IF;
                    RAISE EXCEPTION 'invoice-reserved expenses cannot be changed';
                END IF;
                IF current_setting('actaz.case_expense_state', true) IS DISTINCT FROM 'on'
                   AND (OLD.status <> 'registrada' OR NEW.status IS DISTINCT FROM OLD.status
                        OR NEW.funding_state IS DISTINCT FROM OLD.funding_state) THEN
                    RAISE EXCEPTION 'case expense state changes require the expense service';
                END IF;
                IF NEW.firm_id IS DISTINCT FROM OLD.firm_id OR NEW.legal_case_id IS DISTINCT FROM OLD.legal_case_id
                   OR NEW.created_by IS DISTINCT FROM OLD.created_by OR NEW.created_at IS DISTINCT FROM OLD.created_at THEN
                    RAISE EXCEPTION 'case expense ownership is immutable';
                END IF;
                IF OLD.invoice_id IS NOT NULL AND NEW.invoice_id IS NOT NULL AND NEW.invoice_id IS DISTINCT FROM OLD.invoice_id THEN
                    RAISE EXCEPTION 'an invoice-reserved expense cannot move to another invoice';
                END IF;
                RETURN NEW;
            END; $$",
        "CREATE FUNCTION guard_invoice_expense_receivable() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE fee_title finance_titles%ROWTYPE; expense_title finance_titles%ROWTYPE;
            BEGIN
                IF TG_OP='UPDATE' AND OLD.status='rascunho' AND NEW.status='emitida' THEN
                    IF NEW.receivable_title_id IS NOT NULL THEN
                        SELECT * INTO fee_title FROM finance_titles WHERE firm_id=NEW.firm_id AND id=NEW.receivable_title_id;
                        IF NOT FOUND OR fee_title.kind<>'receber' OR fee_title.amount_cents<>NEW.gross_cents-NEW.irrf_cents-NEW.csrf_cents-NEW.iss_cents
                           OR NOT EXISTS(SELECT 1 FROM finance_title_links WHERE firm_id=NEW.firm_id AND title_id=NEW.receivable_title_id AND contact_id=NEW.client_contact_id) THEN
                            RAISE EXCEPTION 'invoice fee title does not match its fee subtotal';
                        END IF;
                    ELSIF NEW.gross_cents-NEW.irrf_cents-NEW.csrf_cents-NEW.iss_cents<>0 THEN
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
                    IF NEW.net_cents<>NEW.gross_cents+NEW.expense_cents-NEW.irrf_cents-NEW.csrf_cents-NEW.iss_cents THEN
                        RAISE EXCEPTION 'invoice net amount does not match fee and expense subtotals';
                    END IF;
                END IF;
                RETURN NEW;
            END; $$",
        "CREATE TRIGGER invoice_expense_receivable_guard BEFORE UPDATE OF status ON invoices
            FOR EACH ROW EXECUTE FUNCTION guard_invoice_expense_receivable()",
        "CREATE FUNCTION release_invoice_expense_title_links() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE link RECORD;
            BEGIN
                IF OLD.status='rascunho' AND NEW.status='emitida' THEN
                    FOR link IN SELECT ii.case_expense_id,ii.amount_cents FROM invoice_items ii
                        WHERE ii.firm_id=NEW.firm_id AND ii.invoice_id=NEW.id AND ii.kind='despesa' ORDER BY ii.case_expense_id
                    LOOP
                        INSERT INTO case_expense_title_links(firm_id,expense_id,title_id,allocation_cents,active)
                        VALUES(NEW.firm_id,link.case_expense_id,NEW.expense_receivable_title_id,link.amount_cents,TRUE);
                    END LOOP;
                    PERFORM set_config('actaz.case_expense_state','on',true);
                    UPDATE case_expenses SET status='em_reembolso',updated_at=now()
                        WHERE firm_id=NEW.firm_id AND invoice_id=NEW.id AND status='registrada';
                    PERFORM set_config('actaz.case_expense_state','off',true);
                END IF;
                RETURN NEW;
            END; $$",
        "CREATE TRIGGER invoice_emit_links_expenses AFTER UPDATE OF status ON invoices
            FOR EACH ROW EXECUTE FUNCTION release_invoice_expense_title_links()",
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
                    IF EXISTS (SELECT 1 FROM invoices i WHERE i.firm_id=OLD.firm_id AND (i.receivable_title_id=OLD.id OR i.expense_receivable_title_id=OLD.id) AND i.status<>'cancelada')
                       AND COALESCE(current_setting('actaz.invoice_cancel',true),'') <> 'on'
                    THEN RAISE EXCEPTION 'cancele pela fatura'; END IF;
                    IF EXISTS (SELECT 1 FROM finance_title_settlements WHERE firm_id=OLD.firm_id AND title_id=OLD.id AND reversed_by_entry_id IS NULL)
                    THEN RAISE EXCEPTION 'titles with active settlements cannot be cancelled'; END IF;
                END IF;
                RETURN NEW;
            END; $$",
        "CREATE OR REPLACE FUNCTION guard_invoice() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE old_has_nsfe BOOLEAN;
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
                       NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.csrf_cents,NEW.iss_cents,NEW.net_cents,NEW.csrf_cumulative_cents,
                       NEW.nsfe_number,NEW.nsfe_issued_on,NEW.cancellation_reason,NEW.receivable_title_id,NEW.expense_receivable_title_id,NEW.cancellation_txid,NEW.created_by,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.status,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                       OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.csrf_cents,OLD.iss_cents,OLD.net_cents,OLD.csrf_cumulative_cents,
                       OLD.nsfe_number,OLD.nsfe_issued_on,OLD.cancellation_reason,OLD.receivable_title_id,OLD.expense_receivable_title_id,OLD.cancellation_txid,OLD.created_by,OLD.created_at)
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
                    IF old_has_nsfe OR (NEW.nsfe_number IS NULL)<>(NEW.nsfe_issued_on IS NULL)
                       OR ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.status,NEW.invoice_number,NEW.issued_on,NEW.due_on,NEW.competence_month,
                        NEW.service_description,NEW.free_text_encrypted,NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.csrf_cents,NEW.iss_cents,
                        NEW.net_cents,NEW.csrf_cumulative_cents,NEW.cancellation_reason,NEW.receivable_title_id,NEW.expense_receivable_title_id,NEW.cancellation_txid,NEW.created_by,NEW.created_at)
                       IS DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.status,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                        OLD.service_description,OLD.free_text_encrypted,OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.csrf_cents,OLD.iss_cents,
                        OLD.net_cents,OLD.csrf_cumulative_cents,OLD.cancellation_reason,OLD.receivable_title_id,OLD.expense_receivable_title_id,OLD.cancellation_txid,OLD.created_by,OLD.created_at)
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
                    IF NEW.cancellation_reason IS NULL OR length(btrim(NEW.cancellation_reason)) NOT BETWEEN 1 AND 160 THEN RAISE EXCEPTION 'cancellation reason is required'; END IF;
                    IF EXISTS (SELECT 1 FROM finance_title_settlements WHERE firm_id=OLD.firm_id AND title_id IN (OLD.receivable_title_id,OLD.expense_receivable_title_id) AND reversed_by_entry_id IS NULL)
                       OR (OLD.receivable_title_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM finance_titles WHERE firm_id=OLD.firm_id AND id=OLD.receivable_title_id AND status='cancelado' AND cancellation_reason=NEW.cancellation_reason))
                       OR (OLD.expense_receivable_title_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM finance_titles WHERE firm_id=OLD.firm_id AND id=OLD.expense_receivable_title_id AND status='cancelado' AND cancellation_reason=NEW.cancellation_reason))
                    THEN RAISE EXCEPTION 'invoice cancellation requires its unsettled receivable titles to be cancelled'; END IF;
                    RETURN NEW;
                END IF;
                RAISE EXCEPTION 'invoice state is immutable';
            END; $$",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

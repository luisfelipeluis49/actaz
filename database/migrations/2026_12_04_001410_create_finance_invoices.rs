//! Consolidated invoices and their reservations (#45).
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE firms ADD COLUMN IF NOT EXISTS iss_fixo BOOLEAN NOT NULL DEFAULT FALSE",
        "ALTER TABLE firms ADD COLUMN IF NOT EXISTS iss_retention_bps INTEGER NOT NULL DEFAULT 0 CHECK (iss_retention_bps BETWEEN 0 AND 10000)",
        "ALTER TABLE contacts ADD COLUMN IF NOT EXISTS is_company BOOLEAN NOT NULL DEFAULT FALSE",
        "ALTER TABLE time_entries ADD COLUMN invoice_id BIGINT",
        "CREATE TABLE invoices (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            client_contact_id BIGINT NOT NULL,
            status TEXT NOT NULL DEFAULT 'rascunho' CHECK (status IN ('rascunho','emitida','cancelada')),
            invoice_number TEXT,
            issued_on DATE,
            due_on DATE,
            competence_month DATE NOT NULL CHECK (extract(day FROM competence_month) = 1),
            service_description TEXT,
            free_text_encrypted TEXT,
            public_body_payer BOOLEAN NOT NULL DEFAULT FALSE,
            gross_cents BIGINT NOT NULL DEFAULT 0 CHECK (gross_cents >= 0),
            irrf_cents BIGINT NOT NULL DEFAULT 0 CHECK (irrf_cents >= 0),
            csrf_cents BIGINT NOT NULL DEFAULT 0 CHECK (csrf_cents >= 0),
            iss_cents BIGINT NOT NULL DEFAULT 0 CHECK (iss_cents >= 0),
            net_cents BIGINT NOT NULL DEFAULT 0 CHECK (net_cents >= 0),
            csrf_cumulative_cents BIGINT NOT NULL DEFAULT 0 CHECK (csrf_cumulative_cents >= 0),
            nsfe_number TEXT,
            nsfe_issued_on DATE,
            cancellation_reason VARCHAR(160),
            created_by BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            UNIQUE (firm_id, invoice_number),
            FOREIGN KEY (firm_id, client_contact_id) REFERENCES contacts(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, created_by) REFERENCES firm_user(firm_id, id) ON DELETE RESTRICT,
            CHECK ((status = 'rascunho' AND invoice_number IS NULL AND issued_on IS NULL AND due_on IS NULL) OR
                   (status IN ('emitida','cancelada') AND invoice_number IS NOT NULL AND issued_on IS NOT NULL AND due_on IS NOT NULL)),
            CHECK ((status = 'cancelada') = (cancellation_reason IS NOT NULL)),
            CHECK (cancellation_reason IS NULL OR length(btrim(cancellation_reason)) BETWEEN 1 AND 160),
            CHECK (nsfe_issued_on IS NULL OR nsfe_number IS NOT NULL)
        )",
        "CREATE INDEX invoices_firm_month ON invoices (firm_id, competence_month, status, client_contact_id)",
        "CREATE TABLE invoice_items (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL,
            invoice_id BIGINT NOT NULL,
            kind TEXT NOT NULL CHECK (kind IN ('tempo','manual')),
            time_entry_id BIGINT,
            description TEXT NOT NULL,
            quantity_minutes INTEGER CHECK (quantity_minutes IS NULL OR quantity_minutes BETWEEN 1 AND 1440),
            amount_cents BIGINT NOT NULL CHECK (amount_cents >= 0),
            billing_mode_snapshot TEXT NOT NULL DEFAULT 'por_hora' CHECK (billing_mode_snapshot IN ('por_hora','fixo','mensal','blended')),
            mask_rates_snapshot BOOLEAN NOT NULL DEFAULT FALSE,
            reservation_active BOOLEAN NOT NULL DEFAULT FALSE,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            FOREIGN KEY (firm_id, invoice_id) REFERENCES invoices(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, time_entry_id) REFERENCES time_entries(firm_id, id) ON DELETE RESTRICT,
            CHECK ((kind = 'tempo' AND time_entry_id IS NOT NULL AND quantity_minutes IS NOT NULL) OR
                   (kind = 'manual' AND time_entry_id IS NULL AND quantity_minutes IS NULL AND reservation_active = FALSE AND amount_cents > 0))
        )",
        "CREATE UNIQUE INDEX invoice_items_reserved_time ON invoice_items (firm_id, time_entry_id) WHERE reservation_active AND time_entry_id IS NOT NULL",
        "ALTER TABLE time_entries ADD CONSTRAINT time_entries_invoice_fk FOREIGN KEY (firm_id, invoice_id) REFERENCES invoices(firm_id, id) ON DELETE RESTRICT",
        "CREATE FUNCTION guard_invoice_item() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE invoice_status TEXT;
            BEGIN
                IF TG_OP = 'DELETE' THEN
                    SELECT status INTO invoice_status FROM invoices WHERE firm_id = OLD.firm_id AND id = OLD.invoice_id FOR UPDATE;
                    IF invoice_status <> 'rascunho' THEN RAISE EXCEPTION 'issued invoice items are immutable'; END IF;
                    RETURN OLD;
                END IF;
                SELECT status INTO invoice_status FROM invoices WHERE firm_id = NEW.firm_id AND id = NEW.invoice_id FOR UPDATE;
                IF NEW.reservation_active AND (TG_OP <> 'UPDATE' OR NOT OLD.reservation_active OR OLD.time_entry_id IS DISTINCT FROM NEW.time_entry_id)
                   AND (NEW.kind <> 'tempo' OR NOT EXISTS (
                    SELECT 1 FROM time_entries te JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id
                    WHERE te.firm_id=NEW.firm_id AND te.id=NEW.time_entry_id AND te.status='aprovado' AND te.billable
                      AND te.invoice_id IS NULL AND lc.contact_id=(SELECT client_contact_id FROM invoices WHERE firm_id=NEW.firm_id AND id=NEW.invoice_id)
                      AND NEW.quantity_minutes=te.minutes
                      AND NEW.amount_cents=trunc((te.rate_cents_snapshot::numeric * te.minutes + 30) / 60)::bigint
                )) THEN RAISE EXCEPTION 'invoice item must reserve an approved billable entry for the invoice client'; END IF;
                IF NEW.reservation_active AND TG_OP='UPDATE' AND OLD.reservation_active AND
                   NOT EXISTS (SELECT 1 FROM time_entries te JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id
                       WHERE te.firm_id=NEW.firm_id AND te.id=NEW.time_entry_id AND te.status='aprovado' AND te.billable
                         AND te.invoice_id=NEW.invoice_id AND lc.contact_id=(SELECT client_contact_id FROM invoices WHERE firm_id=NEW.firm_id AND id=NEW.invoice_id)
                         AND NEW.quantity_minutes=te.minutes
                         AND NEW.amount_cents=trunc((te.rate_cents_snapshot::numeric * te.minutes + 30) / 60)::bigint)
                THEN RAISE EXCEPTION 'reserved invoice items must match the linked approved time snapshot'; END IF;
                IF invoice_status <> 'rascunho' AND current_setting('actaz.invoice_cancel', true) IS DISTINCT FROM 'on' THEN
                    RAISE EXCEPTION 'issued invoice items are immutable';
                END IF;
                IF TG_OP = 'UPDATE' AND OLD.reservation_active IS DISTINCT FROM NEW.reservation_active AND
                   NOT (invoice_status = 'cancelada' AND current_setting('actaz.invoice_cancel',true)='on' AND NEW.reservation_active=FALSE)
                THEN RAISE EXCEPTION 'invoice reservations can only be released during cancellation'; END IF;
                IF TG_OP = 'UPDATE' AND invoice_status <> 'rascunho' AND
                   ROW(NEW.id,NEW.firm_id,NEW.invoice_id,NEW.kind,NEW.time_entry_id,NEW.description,NEW.quantity_minutes,NEW.amount_cents,NEW.billing_mode_snapshot,NEW.mask_rates_snapshot,NEW.created_at)
                   IS DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.invoice_id,OLD.kind,OLD.time_entry_id,OLD.description,OLD.quantity_minutes,OLD.amount_cents,OLD.billing_mode_snapshot,OLD.mask_rates_snapshot,OLD.created_at)
                THEN
                    IF current_setting('actaz.invoice_key_rotation',true) IS DISTINCT FROM 'on' OR
                       ROW(NEW.id,NEW.firm_id,NEW.invoice_id,NEW.kind,NEW.time_entry_id,NEW.quantity_minutes,NEW.amount_cents,NEW.billing_mode_snapshot,NEW.mask_rates_snapshot,NEW.reservation_active,NEW.created_at)
                       IS DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.invoice_id,OLD.kind,OLD.time_entry_id,OLD.quantity_minutes,OLD.amount_cents,OLD.billing_mode_snapshot,OLD.mask_rates_snapshot,OLD.reservation_active,OLD.created_at)
                    THEN RAISE EXCEPTION 'issued invoice item data is immutable'; END IF;
                END IF;
                RETURN NEW;
            END; $$",
        "CREATE TRIGGER invoice_items_guard BEFORE INSERT OR UPDATE OR DELETE ON invoice_items FOR EACH ROW EXECUTE FUNCTION guard_invoice_item()",
        "CREATE FUNCTION guard_invoice() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP = 'DELETE' THEN
                    IF OLD.status = 'rascunho' AND current_setting('actaz.invoice_draft_delete', true) = 'on' THEN RETURN OLD; END IF;
                    RAISE EXCEPTION 'invoices are retained';
                END IF;
                IF TG_OP = 'UPDATE' AND OLD.status = 'rascunho' AND NEW.status = 'rascunho' THEN RETURN NEW; END IF;
                IF TG_OP = 'UPDATE' AND OLD.status = 'rascunho' AND NEW.status = 'emitida' THEN
                    IF current_setting('actaz.invoice_emit', true) IS DISTINCT FROM 'on' THEN
                        RAISE EXCEPTION 'invoice emission requires the invoicing service transaction';
                    END IF;
                    IF ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.competence_month,NEW.created_by,NEW.created_at)
                       IS DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.competence_month,OLD.created_by,OLD.created_at)
                    THEN RAISE EXCEPTION 'invoice identity is immutable'; END IF;
                    RETURN NEW;
                END IF;
                IF TG_OP = 'UPDATE' AND OLD.status IN ('emitida','cancelada') AND NEW.status=OLD.status AND
                   ROW(NEW.nsfe_number,NEW.nsfe_issued_on) IS DISTINCT FROM ROW(OLD.nsfe_number,OLD.nsfe_issued_on) THEN
                    IF ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.status,NEW.invoice_number,NEW.issued_on,NEW.due_on,NEW.competence_month,
                        NEW.service_description,NEW.free_text_encrypted,NEW.public_body_payer,NEW.gross_cents,NEW.irrf_cents,NEW.csrf_cents,
                        NEW.iss_cents,NEW.net_cents,NEW.csrf_cumulative_cents,NEW.cancellation_reason,NEW.created_by,NEW.created_at)
                       IS DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.status,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                        OLD.service_description,OLD.free_text_encrypted,OLD.public_body_payer,OLD.gross_cents,OLD.irrf_cents,OLD.csrf_cents,
                        OLD.iss_cents,OLD.net_cents,OLD.csrf_cumulative_cents,OLD.cancellation_reason,OLD.created_by,OLD.created_at)
                    THEN RAISE EXCEPTION 'issued invoices are immutable'; END IF;
                    RETURN NEW;
                END IF;
                IF TG_OP = 'UPDATE' AND OLD.status IN ('emitida','cancelada') AND
                   current_setting('actaz.invoice_key_rotation',true) = 'on' AND
                   ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.status,NEW.invoice_number,NEW.issued_on,NEW.due_on,NEW.competence_month,
                       NEW.service_description,NEW.public_body_payer,NEW.gross_cents,NEW.irrf_cents,NEW.csrf_cents,NEW.iss_cents,NEW.net_cents,
                       NEW.csrf_cumulative_cents,NEW.nsfe_number,NEW.nsfe_issued_on,NEW.cancellation_reason,NEW.created_by,NEW.created_at)
                   IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.status,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                       OLD.service_description,OLD.public_body_payer,OLD.gross_cents,OLD.irrf_cents,OLD.csrf_cents,OLD.iss_cents,OLD.net_cents,
                       OLD.csrf_cumulative_cents,OLD.nsfe_number,OLD.nsfe_issued_on,OLD.cancellation_reason,OLD.created_by,OLD.created_at) THEN RETURN NEW; END IF;
                IF TG_OP = 'UPDATE' AND OLD.status = 'emitida' AND NEW.status = 'cancelada' AND
                   ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.invoice_number,NEW.issued_on,NEW.due_on,NEW.competence_month,
                       NEW.service_description,NEW.free_text_encrypted,NEW.public_body_payer,NEW.gross_cents,NEW.irrf_cents,NEW.csrf_cents,
                       NEW.iss_cents,NEW.net_cents,NEW.csrf_cumulative_cents,NEW.nsfe_number,NEW.nsfe_issued_on,NEW.created_by,NEW.created_at)
                   IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                       OLD.service_description,OLD.free_text_encrypted,OLD.public_body_payer,OLD.gross_cents,OLD.irrf_cents,OLD.csrf_cents,
                       OLD.iss_cents,OLD.net_cents,OLD.csrf_cumulative_cents,OLD.nsfe_number,OLD.nsfe_issued_on,OLD.created_by,OLD.created_at)
                   AND current_setting('actaz.invoice_cancel', true) = 'on' THEN
                    IF EXISTS (SELECT 1 FROM finance_title_settlements s JOIN finance_titles t ON t.firm_id=s.firm_id AND t.id=s.title_id
                        WHERE t.firm_id=OLD.firm_id AND t.document_number=OLD.invoice_number AND s.reversed_by_entry_id IS NULL)
                       OR NOT EXISTS (SELECT 1 FROM finance_titles t WHERE t.firm_id=OLD.firm_id AND t.document_number=OLD.invoice_number
                            AND t.status='cancelado' AND t.cancellation_reason=NEW.cancellation_reason)
                    THEN RAISE EXCEPTION 'invoice cancellation requires an unsettled cancelled receivable title'; END IF;
                    RETURN NEW;
                END IF;
                RAISE EXCEPTION 'invoice state is immutable';
            END; $$",
        "CREATE TRIGGER invoices_guard BEFORE UPDATE OR DELETE ON invoices FOR EACH ROW EXECUTE FUNCTION guard_invoice()",
        "CREATE FUNCTION guard_invoice_time_entry() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE target invoices%ROWTYPE;
            BEGIN
                IF TG_OP = 'UPDATE' AND NEW.invoice_id IS DISTINCT FROM OLD.invoice_id THEN
                    IF NEW.invoice_id IS NOT NULL THEN
                        SELECT * INTO target FROM invoices WHERE firm_id=NEW.firm_id AND id=NEW.invoice_id;
                        IF target.status <> 'rascunho' THEN RAISE EXCEPTION 'time entry reservation requires draft'; END IF;
                        IF NEW.status <> 'aprovado' THEN RAISE EXCEPTION 'reserved time entries must stay approved'; END IF;
                        IF NOT EXISTS (SELECT 1 FROM invoice_items WHERE firm_id=NEW.firm_id AND invoice_id=NEW.invoice_id
                            AND time_entry_id=NEW.id AND reservation_active) THEN RAISE EXCEPTION 'invoice link requires an active item reservation'; END IF;
                    ELSIF OLD.invoice_id IS NOT NULL THEN
                        SELECT * INTO target FROM invoices WHERE firm_id=OLD.firm_id AND id=OLD.invoice_id;
                        IF NOT ((target.status='cancelada' AND current_setting('actaz.invoice_cancel', true)='on') OR
                                (target.status='rascunho' AND current_setting('actaz.invoice_draft_release', true)='on'))
                        THEN RAISE EXCEPTION 'time entry invoice link can only clear while releasing a draft or cancelling its invoice'; END IF;
                    END IF;
                END IF;
                RETURN NEW;
            END; $$",
        "CREATE TRIGGER time_entries_invoice_guard BEFORE UPDATE OF invoice_id ON time_entries FOR EACH ROW EXECUTE FUNCTION guard_invoice_time_entry()",
        "CREATE OR REPLACE FUNCTION guard_billed_time_entry() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF OLD.status = 'faturado' THEN
                    IF TG_OP = 'DELETE' OR NOT (
                        (
                            current_setting('actaz.invoice_cancel', true) = 'on' AND NEW.status = 'aprovado'
                            AND NEW.invoice_id IS NULL AND OLD.invoice_id IS NOT NULL
                            AND EXISTS (SELECT 1 FROM invoices WHERE firm_id=OLD.firm_id AND id=OLD.invoice_id AND status='cancelada')
                            AND ROW(NEW.id,NEW.firm_id,NEW.membership_id,NEW.legal_case_id,NEW.worked_on,NEW.minutes,NEW.description,NEW.billable,
                                NEW.rate_cents_snapshot,NEW.band_code_snapshot,NEW.created_at,NEW.updated_at)
                                IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.membership_id,OLD.legal_case_id,OLD.worked_on,OLD.minutes,OLD.description,OLD.billable,
                                OLD.rate_cents_snapshot,OLD.band_code_snapshot,OLD.created_at,OLD.updated_at)
                        ) OR (
                            current_setting('actaz.timesheets_key_rotation',true) = 'on'
                            AND NEW.description IS DISTINCT FROM OLD.description
                            AND ROW(NEW.id,NEW.firm_id,NEW.membership_id,NEW.legal_case_id,NEW.worked_on,NEW.minutes,NEW.billable,NEW.status,
                                NEW.rate_cents_snapshot,NEW.band_code_snapshot,NEW.invoice_id,NEW.created_at,NEW.updated_at)
                                IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.membership_id,OLD.legal_case_id,OLD.worked_on,OLD.minutes,OLD.billable,OLD.status,
                                OLD.rate_cents_snapshot,OLD.band_code_snapshot,OLD.invoice_id,OLD.created_at,OLD.updated_at)
                        )
                    ) THEN RAISE EXCEPTION 'billed time entries are immutable'; END IF;
                END IF;
                IF TG_OP = 'DELETE' AND OLD.status NOT IN ('rascunho','enviado') THEN RAISE EXCEPTION 'only draft or submitted time entries may be deleted'; END IF;
                IF TG_OP = 'DELETE' THEN RETURN OLD; END IF;
                RETURN NEW;
            END; $$",
        "CREATE OR REPLACE FUNCTION guard_time_entry_transition() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP = 'UPDATE' AND OLD.status <> NEW.status AND NOT (
                    (OLD.status='rascunho' AND NEW.status='enviado') OR (OLD.status='enviado' AND NEW.status='aprovado') OR
                    (OLD.status='aprovado' AND NEW.status='enviado') OR (OLD.status='aprovado' AND NEW.status='faturado') OR
                    (OLD.status='faturado' AND NEW.status='aprovado' AND current_setting('actaz.invoice_cancel',true)='on')
                ) THEN RAISE EXCEPTION 'invalid time entry status transition'; END IF;
                IF OLD.invoice_id IS NOT NULL AND OLD.status='aprovado' AND NEW.status IS DISTINCT FROM OLD.status AND NEW.status <> 'faturado'
                THEN RAISE EXCEPTION 'reserved time entries cannot leave approved status'; END IF;
                IF OLD.status = 'aprovado' AND NEW.status = 'faturado' AND NOT EXISTS (
                    SELECT 1 FROM invoices i JOIN invoice_items ii ON ii.firm_id=i.firm_id AND ii.invoice_id=i.id
                    WHERE i.firm_id=NEW.firm_id AND i.id=NEW.invoice_id AND i.status='emitida'
                      AND ii.time_entry_id=NEW.id AND ii.reservation_active
                ) THEN RAISE EXCEPTION 'billing requires an emitted invoice item'; END IF;
                IF OLD.status IN ('aprovado','faturado') AND
                   NOT (current_setting('actaz.timesheets_key_rotation',true) = 'on' AND
                       ROW(NEW.id,NEW.firm_id,NEW.membership_id,NEW.legal_case_id,NEW.worked_on,NEW.minutes,NEW.billable,NEW.status,
                           NEW.rate_cents_snapshot,NEW.band_code_snapshot,NEW.invoice_id,NEW.created_at,NEW.updated_at)
                           IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.membership_id,OLD.legal_case_id,OLD.worked_on,OLD.minutes,OLD.billable,OLD.status,
                           OLD.rate_cents_snapshot,OLD.band_code_snapshot,OLD.invoice_id,OLD.created_at,OLD.updated_at))
                   AND
                   (NEW.minutes IS DISTINCT FROM OLD.minutes OR NEW.worked_on IS DISTINCT FROM OLD.worked_on OR NEW.description IS DISTINCT FROM OLD.description OR
                    NEW.billable IS DISTINCT FROM OLD.billable OR NEW.legal_case_id IS DISTINCT FROM OLD.legal_case_id OR NEW.membership_id IS DISTINCT FROM OLD.membership_id)
                THEN RAISE EXCEPTION 'approved time entries are immutable'; END IF;
                IF OLD.status IN ('aprovado','faturado') AND
                   (NEW.rate_cents_snapshot IS DISTINCT FROM OLD.rate_cents_snapshot OR NEW.band_code_snapshot IS DISTINCT FROM OLD.band_code_snapshot)
                   AND NOT (OLD.status='aprovado' AND NEW.status='enviado' AND NEW.rate_cents_snapshot IS NULL
                       AND NEW.band_code_snapshot IS NULL AND OLD.invoice_id IS NULL AND NEW.invoice_id IS NULL)
                THEN RAISE EXCEPTION 'approved rate snapshots are immutable'; END IF;
                RETURN NEW;
            END; $$",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

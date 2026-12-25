use laravel::db::Transaction;

/// Monthly fees and the instalments of fixed fees on invoices (#519, ADR 0099).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in PLANS.iter().chain(CLOSINGS).chain(ANSWERS).chain(ITEMS).chain(GUARDS).copied() {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

/// How each case bills the fee it agreed. Months are stored as their first day.
const PLANS: &[&str] = &[
    "CREATE TABLE case_fee_plans (
        id BIGSERIAL PRIMARY KEY,
        firm_id BIGINT NOT NULL,
        legal_case_id BIGINT NOT NULL,
        first_month DATE CHECK (EXTRACT(DAY FROM first_month) = 1),
        last_month DATE CHECK (EXTRACT(DAY FROM last_month) = 1),
        saved_on DATE NOT NULL,
        agreement_version INTEGER NOT NULL,
        revision INTEGER NOT NULL DEFAULT 1,
        updated_by BIGINT NOT NULL,
        created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        UNIQUE (firm_id, legal_case_id),
        CHECK (last_month IS NULL OR (first_month IS NOT NULL AND last_month >= first_month)),
        FOREIGN KEY (firm_id, legal_case_id) REFERENCES legal_cases(firm_id, id) ON DELETE RESTRICT,
        FOREIGN KEY (firm_id, updated_by) REFERENCES firm_user(firm_id, id) ON DELETE RESTRICT
    )",
    "CREATE TABLE case_fee_pauses (
        id BIGSERIAL PRIMARY KEY,
        firm_id BIGINT NOT NULL,
        legal_case_id BIGINT NOT NULL,
        from_month DATE NOT NULL CHECK (EXTRACT(DAY FROM from_month) = 1),
        to_month DATE CHECK (EXTRACT(DAY FROM to_month) = 1),
        CHECK (to_month IS NULL OR to_month >= from_month),
        FOREIGN KEY (firm_id, legal_case_id) REFERENCES case_fee_plans(firm_id, legal_case_id) ON DELETE RESTRICT
    )",
    "CREATE INDEX case_fee_pauses_case ON case_fee_pauses (firm_id, legal_case_id)",
    // What a person typed as charged of a fixed fee without its instalments. A case can have more than one such fee, and
    // each is known by the version with which it began.
    "CREATE TABLE case_fee_charged_before (
        firm_id BIGINT NOT NULL,
        legal_case_id BIGINT NOT NULL,
        agreement_version INTEGER NOT NULL,
        amount_cents BIGINT NOT NULL CHECK (amount_cents > 0),
        PRIMARY KEY (firm_id, legal_case_id, agreement_version),
        FOREIGN KEY (firm_id, legal_case_id) REFERENCES case_fee_plans(firm_id, legal_case_id) ON DELETE RESTRICT
    )",
    "CREATE TABLE case_fee_instalments (
        id BIGSERIAL PRIMARY KEY,
        firm_id BIGINT NOT NULL,
        legal_case_id BIGINT NOT NULL,
        agreement_version INTEGER NOT NULL,
        client_contact_id BIGINT,
        number INTEGER NOT NULL CHECK (number > 0),
        total INTEGER NOT NULL CHECK (total >= number),
        due_on DATE NOT NULL,
        amount_cents BIGINT NOT NULL CHECK (amount_cents > 0),
        created_by BIGINT NOT NULL,
        created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        removed_at TIMESTAMPTZ,
        given_up BOOLEAN NOT NULL DEFAULT FALSE CHECK (NOT given_up OR removed_at IS NOT NULL),
        UNIQUE (firm_id, id),
        FOREIGN KEY (firm_id, legal_case_id) REFERENCES case_fee_plans(firm_id, legal_case_id) ON DELETE RESTRICT,
        FOREIGN KEY (firm_id, client_contact_id) REFERENCES contacts(firm_id, id) ON DELETE RESTRICT,
        FOREIGN KEY (firm_id, created_by) REFERENCES firm_user(firm_id, id) ON DELETE RESTRICT
    )",
    "CREATE INDEX case_fee_instalments_case ON case_fee_instalments (firm_id, legal_case_id) WHERE removed_at IS NULL",
];

/// When a case was closed and opened again. Its status and `closed_on` say only how it is now, so every writer of a
/// status leaves a row here.
const CLOSINGS: &[&str] = &[
    "CREATE TABLE legal_case_reopenings (
        id BIGSERIAL PRIMARY KEY,
        firm_id BIGINT NOT NULL,
        legal_case_id BIGINT NOT NULL,
        closed_on DATE,
        reopened_on DATE NOT NULL,
        FOREIGN KEY (firm_id, legal_case_id) REFERENCES legal_cases(firm_id, id) ON DELETE CASCADE
    )",
    "CREATE INDEX legal_case_reopenings_case ON legal_case_reopenings (firm_id, legal_case_id)",
    "CREATE FUNCTION record_legal_case_reopening() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
            INSERT INTO legal_case_reopenings(firm_id,legal_case_id,closed_on,reopened_on)
            VALUES(OLD.firm_id,OLD.id,OLD.closed_on,(now() AT TIME ZONE 'America/Sao_Paulo')::date);
            RETURN NULL;
        END; $$",
    "CREATE TRIGGER legal_cases_reopening AFTER UPDATE OF status ON legal_cases FOR EACH ROW
        WHEN (OLD.status IN ('closed','archived') AND NEW.status NOT IN ('closed','archived'))
        EXECUTE FUNCTION record_legal_case_reopening()",
];

/// What a person says about an amount: whether a new fee replaces the one before it, and what a fee event or a fee
/// kept from a client's money stands for.
const ANSWERS: &[&str] = &[
    "ALTER TABLE case_fee_agreements ADD COLUMN adds_to_previous BOOLEAN",
    // The function of 2026_12_05_000010. An old version can be answered once; nothing else of it ever changes.
    "CREATE OR REPLACE FUNCTION case_fee_agreement_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
            IF current_setting('actaz.case_fee_key_rotation',true)='on'
               AND (to_jsonb(NEW)-'contract_reference_encrypted'-'retention_clause_encrypted') =
                   (to_jsonb(OLD)-'contract_reference_encrypted'-'retention_clause_encrypted') THEN RETURN NEW; END IF;
            IF TG_OP='UPDATE' AND OLD.adds_to_previous IS NULL
               AND (to_jsonb(NEW)-'adds_to_previous') = (to_jsonb(OLD)-'adds_to_previous') THEN RETURN NEW; END IF;
            RAISE EXCEPTION 'case fee agreements are append only';
        END; $$",
    "ALTER TABLE case_fee_events
        ADD COLUMN fee_target TEXT CHECK (fee_target IN ('mes','parcela','nenhum')),
        ADD COLUMN fee_month DATE CHECK (EXTRACT(DAY FROM fee_month) = 1),
        ADD COLUMN fee_instalment_id BIGINT,
        ADD CHECK ((fee_target IS NOT DISTINCT FROM 'mes') = (fee_month IS NOT NULL)),
        ADD CHECK ((fee_target IS NOT DISTINCT FROM 'parcela') = (fee_instalment_id IS NOT NULL)),
        ADD CHECK (fee_target IS NULL OR event_kind = 'contratual'),
        ADD FOREIGN KEY (firm_id, fee_instalment_id) REFERENCES case_fee_instalments(firm_id, id) ON DELETE RESTRICT",
    "CREATE INDEX case_fee_events_instalment ON case_fee_events (firm_id, fee_instalment_id) WHERE fee_instalment_id IS NOT NULL",
    // Beside the statement, which never changes. Without a row nobody was asked. `legal_case_id` is the case of the
    // month or instalment, because a receipt may have none.
    "CREATE TABLE client_fund_statement_fees (
        firm_id BIGINT NOT NULL,
        statement_id BIGINT NOT NULL,
        legal_case_id BIGINT,
        fee_target TEXT NOT NULL CHECK (fee_target IN ('mes','parcela','nenhum')),
        fee_month DATE CHECK (EXTRACT(DAY FROM fee_month) = 1),
        fee_instalment_id BIGINT,
        answered_by BIGINT NOT NULL,
        updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        PRIMARY KEY (firm_id, statement_id),
        CHECK ((fee_target = 'nenhum') = (legal_case_id IS NULL)),
        CHECK ((fee_target = 'mes') = (fee_month IS NOT NULL)),
        CHECK ((fee_target = 'parcela') = (fee_instalment_id IS NOT NULL)),
        FOREIGN KEY (firm_id, statement_id) REFERENCES client_fund_statements(firm_id, id) ON DELETE RESTRICT,
        FOREIGN KEY (firm_id, legal_case_id) REFERENCES legal_cases(firm_id, id) ON DELETE RESTRICT,
        FOREIGN KEY (firm_id, fee_instalment_id) REFERENCES case_fee_instalments(firm_id, id) ON DELETE RESTRICT,
        FOREIGN KEY (firm_id, answered_by) REFERENCES firm_user(firm_id, id) ON DELETE RESTRICT
    )",
    "CREATE INDEX client_fund_statement_fees_case ON client_fund_statement_fees (firm_id, legal_case_id) WHERE legal_case_id IS NOT NULL",
    "CREATE FUNCTION fee_instalment_charged_cents(p_firm_id BIGINT, p_instalment_id BIGINT) RETURNS BIGINT LANGUAGE sql STABLE AS $$
        SELECT (COALESCE((SELECT sum(amount_cents) FROM case_fee_events WHERE firm_id=p_firm_id
                    AND fee_instalment_id=p_instalment_id AND stage IN ('a_receber','receita_realizada')),0)
              + COALESCE((SELECT sum(s.fees_cents) FROM client_fund_statement_fees f
                    JOIN client_fund_statements s ON s.firm_id=f.firm_id AND s.id=f.statement_id
                    WHERE f.firm_id=p_firm_id AND f.fee_instalment_id=p_instalment_id
                      AND NOT EXISTS (SELECT 1 FROM client_fund_statement_reversals r
                                      WHERE r.firm_id=s.firm_id AND r.statement_id=s.id)),0))::bigint
        $$",
];

const ITEMS: &[&str] = &[
    "ALTER TABLE invoice_items
        ADD COLUMN fee_case_id BIGINT,
        ADD COLUMN fee_month DATE CHECK (EXTRACT(DAY FROM fee_month) = 1),
        ADD COLUMN fee_instalment_id BIGINT,
        ADD COLUMN fee_subtracted_cents BIGINT NOT NULL DEFAULT 0
            CHECK (fee_subtracted_cents = 0 OR (fee_subtracted_cents > 0 AND kind = 'honorario')),
        ADD FOREIGN KEY (firm_id, fee_case_id) REFERENCES legal_cases(firm_id, id) ON DELETE RESTRICT,
        ADD FOREIGN KEY (firm_id, fee_instalment_id) REFERENCES case_fee_instalments(firm_id, id) ON DELETE RESTRICT",
    "ALTER TABLE invoice_items DROP CONSTRAINT invoice_items_kind_check",
    "ALTER TABLE invoice_items ADD CONSTRAINT invoice_items_kind_check CHECK (kind IN ('tempo','manual','despesa','honorario'))",
    "ALTER TABLE invoice_items DROP CONSTRAINT invoice_items_source_check",
    "ALTER TABLE invoice_items ADD CONSTRAINT invoice_items_source_check CHECK (
        (kind = 'honorario') = (fee_case_id IS NOT NULL)
        AND (fee_case_id IS NOT NULL) = (num_nonnulls(fee_month, fee_instalment_id) = 1)
        AND num_nonnulls(fee_month, fee_instalment_id) <= 1
        AND ((kind='tempo' AND time_entry_id IS NOT NULL AND case_expense_id IS NULL AND quantity_minutes IS NOT NULL) OR
            (kind='manual' AND time_entry_id IS NULL AND case_expense_id IS NULL AND quantity_minutes IS NULL AND reservation_active=FALSE AND amount_cents > 0) OR
            (kind='despesa' AND time_entry_id IS NULL AND case_expense_id IS NOT NULL AND quantity_minutes IS NULL AND reservation_active=FALSE AND amount_cents > 0) OR
            (kind='honorario' AND time_entry_id IS NULL AND case_expense_id IS NULL AND quantity_minutes IS NULL AND amount_cents > 0)))",
    // Whatever two people do at once, a month and an instalment are on one invoice.
    "CREATE UNIQUE INDEX invoice_items_reserved_fee_month ON invoice_items (firm_id, fee_case_id, fee_month)
        WHERE reservation_active AND fee_month IS NOT NULL",
    "CREATE UNIQUE INDEX invoice_items_reserved_fee_instalment ON invoice_items (firm_id, fee_instalment_id)
        WHERE reservation_active AND fee_instalment_id IS NOT NULL",
    // The function of 2026_12_04_001430, with the fee columns and what a fee item must match.
    "CREATE OR REPLACE FUNCTION guard_invoice_item() RETURNS trigger LANGUAGE plpgsql AS $$
        DECLARE old_status TEXT; new_status TEXT; stored_cancellation_txid BIGINT; rotated TEXT[]:=ARRAY['description','member_name_snapshot'];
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
               AND (to_jsonb(NEW) - rotated) = (to_jsonb(OLD) - rotated)
            THEN RETURN NEW; END IF;
            IF TG_OP='UPDATE' AND new_status='cancelada' AND old_status IN ('emitida','cancelada')
               AND COALESCE(current_setting('actaz.invoice_cancel',true),'')='on'
               AND stored_cancellation_txid=txid_current()
               AND (to_jsonb(NEW) - 'reservation_active') = (to_jsonb(OLD) - 'reservation_active')
               AND OLD.reservation_active AND NOT NEW.reservation_active THEN RETURN NEW; END IF;
            IF old_status IS DISTINCT FROM 'rascunho' OR new_status IS DISTINCT FROM 'rascunho' THEN
                RAISE EXCEPTION 'issued invoice items are immutable';
            END IF;
            IF NEW.kind='honorario' THEN
                IF TG_OP='UPDATE' AND (to_jsonb(NEW) - rotated) = (to_jsonb(OLD) - rotated) THEN RETURN NEW; END IF;
                IF NOT NEW.reservation_active OR NOT EXISTS (
                     SELECT 1 FROM legal_cases lc JOIN invoices i ON i.firm_id=lc.firm_id AND i.id=NEW.invoice_id
                     WHERE lc.firm_id=NEW.firm_id AND lc.id=NEW.fee_case_id AND (i.client_contact_id=lc.contact_id
                       OR EXISTS (SELECT 1 FROM case_fee_agreements a WHERE a.firm_id=lc.firm_id AND a.legal_case_id=lc.id
                         AND a.client_contact_id=i.client_contact_id)
                       OR EXISTS (SELECT 1 FROM case_fee_instalments part WHERE part.firm_id=lc.firm_id AND part.id=NEW.fee_instalment_id
                         AND part.client_contact_id=i.client_contact_id)))
                   OR (NEW.fee_instalment_id IS NOT NULL AND NOT EXISTS (
                     SELECT 1 FROM case_fee_instalments part
                     WHERE part.firm_id=NEW.firm_id AND part.id=NEW.fee_instalment_id AND part.legal_case_id=NEW.fee_case_id
                       AND part.removed_at IS NULL AND part.amount_cents=NEW.amount_cents+NEW.fee_subtracted_cents
                       AND NEW.fee_subtracted_cents=fee_instalment_charged_cents(part.firm_id,part.id)))
                THEN RAISE EXCEPTION 'invoice fee item must reserve an agreed fee of the invoice client'; END IF;
                RETURN NEW;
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
];

const GUARDS: &[&str] = &[
    // A removed instalment, and whether it was given up, never changes again.
    // An instalment that an invoice, an event or a statement of client money charges stays as it was charged.
    "CREATE FUNCTION guard_case_fee_instalment() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
            IF TG_OP='DELETE' OR OLD.removed_at IS NOT NULL OR NEW.removed_at IS NULL
               OR (to_jsonb(NEW) - 'removed_at' - 'given_up') <> (to_jsonb(OLD) - 'removed_at' - 'given_up') THEN
                RAISE EXCEPTION 'fee instalments can only be taken out of the plan';
            END IF;
            IF EXISTS (SELECT 1 FROM invoice_items WHERE firm_id=OLD.firm_id AND fee_instalment_id=OLD.id AND reservation_active) THEN
                RAISE EXCEPTION 'the instalment is on an invoice';
            END IF;
            IF fee_instalment_charged_cents(OLD.firm_id,OLD.id) > 0 THEN
                RAISE EXCEPTION 'something else already charges the instalment';
            END IF;
            RETURN NEW;
        END; $$",
    "CREATE TRIGGER case_fee_instalments_guard BEFORE UPDATE OR DELETE ON case_fee_instalments
        FOR EACH ROW EXECUTE FUNCTION guard_case_fee_instalment()",
    // When a case is sealed, its number leaves the invoices too. Only then may an issued item change: the number gives
    // way to the words for a sealed case, and nothing else.
    "CREATE FUNCTION hides_sealed_case(old_item invoice_items, new_item invoice_items) RETURNS boolean LANGUAGE sql STABLE AS $$
        SELECT new_item.case_number_snapshot IS NOT DISTINCT FROM 'Processo restrito'
            AND (to_jsonb(new_item) - 'case_number_snapshot') = (to_jsonb(old_item) - 'case_number_snapshot')
            AND EXISTS (SELECT 1 FROM legal_cases WHERE firm_id=new_item.firm_id AND id=new_item.legal_case_id_snapshot AND is_sealed)
        $$",
    "DROP TRIGGER invoice_items_guard ON invoice_items",
    "CREATE TRIGGER invoice_items_guard BEFORE INSERT OR DELETE ON invoice_items
        FOR EACH ROW EXECUTE FUNCTION guard_invoice_item()",
    "CREATE TRIGGER invoice_items_update_guard BEFORE UPDATE ON invoice_items
        FOR EACH ROW WHEN (NOT hides_sealed_case(OLD, NEW)) EXECUTE FUNCTION guard_invoice_item()",
    "DROP TRIGGER invoice_expense_item_guard ON invoice_items",
    "CREATE TRIGGER invoice_expense_item_guard BEFORE INSERT ON invoice_items
        FOR EACH ROW EXECUTE FUNCTION guard_invoice_expense_item()",
    "CREATE TRIGGER invoice_expense_item_update_guard BEFORE UPDATE ON invoice_items
        FOR EACH ROW WHEN (NOT hides_sealed_case(OLD, NEW)) EXECUTE FUNCTION guard_invoice_expense_item()",
];

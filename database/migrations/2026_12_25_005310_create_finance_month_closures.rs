use laravel::db::Transaction;

/// Closing a month (#519, ADR 0100). The triggers here are the last line for every write path; the services check first
/// and answer in Portuguese. They look only at the columns that change a figure, so key rotation, contact merge, member
/// removal and the automatic status of a title still work in a closed month.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in TABLES
        .iter()
        .chain(&HISTORY)
        .chain(&CHECKS)
        .chain(&LEDGER)
        .chain(&BANK)
    {
        tx.query(*sql).statement().await?;
    }
    Ok(())
}

const TABLES: [&str; 6] = [
    "ALTER TABLE tax_period_confirmations ADD CONSTRAINT tax_period_confirmations_firm_id_id_unique UNIQUE (firm_id, id)",
    // The result is stored, because it depends on settings of the firm that may change later (basis, legal form).
    // `computed` is the estimate of a month that ActaZ does not calculate, which is never "conferido". `payer_split` is who
    // paid an autônomo (PF or PJ), which follows the documents of the contacts.
    "CREATE TABLE finance_month_closures (
        id BIGSERIAL PRIMARY KEY,
        firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
        month DATE NOT NULL CHECK (extract(day FROM month) = 1),
        recognition VARCHAR(16) NOT NULL CHECK (recognition IN ('caixa', 'competencia')),
        income_cents BIGINT NOT NULL,
        expense_cents BIGINT NOT NULL,
        tax_confirmation_id BIGINT,
        computed JSONB,
        payer_split JSONB,
        closed_by_user_id BIGINT REFERENCES users(id) ON DELETE SET NULL,
        closed_by_pseudonym VARCHAR(64),
        closed_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        reopened_by_user_id BIGINT REFERENCES users(id) ON DELETE SET NULL,
        reopened_by_pseudonym VARCHAR(64),
        reopened_at TIMESTAMPTZ,
        reopen_reason_encrypted TEXT,
        UNIQUE (firm_id, id),
        FOREIGN KEY (firm_id, tax_confirmation_id) REFERENCES tax_period_confirmations(firm_id, id) ON DELETE RESTRICT,
        CHECK (tax_confirmation_id IS NULL OR computed IS NULL),
        CHECK ((reopened_at IS NULL) = (reopen_reason_encrypted IS NULL))
    )",
    "CREATE UNIQUE INDEX finance_month_closures_active ON finance_month_closures (firm_id, month) WHERE reopened_at IS NULL",
    "ALTER TABLE finance_entries ADD COLUMN corrects_month DATE CHECK (extract(day FROM corrects_month) = 1)",
    "ALTER TABLE finance_titles ADD COLUMN corrects_month DATE CHECK (extract(day FROM corrects_month) = 1)",
    // The real date of a payment that was booked later because its month was closed.
    "ALTER TABLE finance_charge_settlements ADD COLUMN provider_paid_on DATE",
];

/// The closings are history: a row is reopened once and never deleted.
const HISTORY: [&str; 3] = [
    "CREATE FUNCTION guard_finance_month_closure() RETURNS trigger LANGUAGE plpgsql AS $$
        DECLARE changes TEXT[] := ARRAY['closed_by_user_id','closed_by_pseudonym','reopened_by_user_id',
            'reopened_by_pseudonym','reopened_at','reopen_reason_encrypted'];
        BEGIN
            IF TG_OP <> 'UPDATE' OR (to_jsonb(NEW) - changes) <> (to_jsonb(OLD) - changes)
               OR (NEW.closed_by_user_id IS NOT NULL AND NEW.closed_by_user_id IS DISTINCT FROM OLD.closed_by_user_id) THEN
                RAISE EXCEPTION 'finance_month_closures is append-only';
            END IF;
            IF OLD.reopened_at IS NOT NULL AND (NEW.reopened_at IS DISTINCT FROM OLD.reopened_at
               OR (NEW.reopened_by_user_id IS NOT NULL AND NEW.reopened_by_user_id IS DISTINCT FROM OLD.reopened_by_user_id)
               OR (NEW.reopen_reason_encrypted IS DISTINCT FROM OLD.reopen_reason_encrypted
                   AND current_setting('actaz.month_closure_rotation', true) IS DISTINCT FROM 'on')) THEN
                RAISE EXCEPTION 'a closing is reopened only once';
            END IF;
            RETURN NEW;
        END; $$",
    "CREATE TRIGGER finance_month_closures_history BEFORE UPDATE OR DELETE ON finance_month_closures
        FOR EACH ROW EXECUTE FUNCTION guard_finance_month_closure()",
    "CREATE TRIGGER finance_month_closures_no_truncate BEFORE TRUNCATE ON finance_month_closures
        FOR EACH STATEMENT EXECUTE FUNCTION guard_finance_month_closure()",
];

/// Closing takes `FOR UPDATE` on the firm. A write takes the weaker lock here and only then, in a statement of its own,
/// reads the closings: it is either in the figures that are closed, or it sees the closing.
const CHECKS: [&str; 3] = [
    "CREATE FUNCTION finance_month_is_closed(p_firm_id BIGINT, p_day DATE) RETURNS boolean LANGUAGE plpgsql VOLATILE AS $$
        BEGIN
            PERFORM 1 FROM firms WHERE id = p_firm_id FOR KEY SHARE;
            RETURN EXISTS (SELECT 1 FROM finance_month_closures
                WHERE firm_id = p_firm_id AND month = date_trunc('month', p_day)::date AND reopened_at IS NULL);
        END; $$",
    "CREATE FUNCTION refuse_closed_month(p_firm_id BIGINT, p_day DATE) RETURNS void LANGUAGE plpgsql VOLATILE AS $$
        BEGIN
            IF finance_month_is_closed(p_firm_id, p_day) THEN
                RAISE EXCEPTION 'month % is closed', to_char(p_day, 'YYYY-MM');
            END IF;
        END; $$",
    // What the reversal of an entry corrects: the closed month in which the entry counts.
    "CREATE FUNCTION closed_month_of_entry(p_firm_id BIGINT, p_entry_id BIGINT) RETURNS DATE LANGUAGE sql VOLATILE AS $$
        SELECT CASE WHEN finance_month_is_closed(firm_id, competence_month) THEN competence_month
                    WHEN finance_month_is_closed(firm_id, occurred_on) THEN date_trunc('month', occurred_on)::date END
        FROM finance_entries WHERE firm_id = p_firm_id AND id = p_entry_id
        $$",
];

const LEDGER: [&str; 10] = [
    "CREATE FUNCTION guard_closed_month_entry() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
            PERFORM refuse_closed_month(NEW.firm_id, NEW.occurred_on);
            RETURN NEW;
        END; $$",
    "CREATE TRIGGER finance_entries_closed_month BEFORE INSERT ON finance_entries
        FOR EACH ROW EXECUTE FUNCTION guard_closed_month_entry()",
    // Deferred, because a settlement is stored after its entry: the accrual basis recognizes the title, not its payment.
    "CREATE FUNCTION guard_closed_competence() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
            IF NOT EXISTS (SELECT 1 FROM finance_title_settlements WHERE firm_id = NEW.firm_id AND entry_id = NEW.id) THEN
                PERFORM refuse_closed_month(NEW.firm_id, NEW.competence_month);
            END IF;
            RETURN NULL;
        END; $$",
    "CREATE CONSTRAINT TRIGGER finance_entries_closed_competence AFTER INSERT ON finance_entries
        DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION guard_closed_competence()",
    // Titles of clients' money are outside the books.
    "CREATE FUNCTION guard_closed_month_title() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
            IF TG_OP = 'UPDATE' AND (NEW.amount_cents, NEW.kind, NEW.category_id, NEW.competence_month, NEW.status = 'cancelado')
               IS NOT DISTINCT FROM (OLD.amount_cents, OLD.kind, OLD.category_id, OLD.competence_month, OLD.status = 'cancelado') THEN
                RETURN NEW;
            END IF;
            IF EXISTS (SELECT 1 FROM finance_categories WHERE firm_id = NEW.firm_id AND id = NEW.category_id
                       AND nature = 'passivo_terceiros') THEN
                RETURN NEW;
            END IF;
            PERFORM refuse_closed_month(NEW.firm_id, NEW.competence_month);
            IF TG_OP = 'UPDATE' THEN PERFORM refuse_closed_month(OLD.firm_id, OLD.competence_month); END IF;
            RETURN NEW;
        END; $$",
    "CREATE TRIGGER finance_titles_closed_month BEFORE INSERT OR UPDATE ON finance_titles
        FOR EACH ROW EXECUTE FUNCTION guard_closed_month_title()",
    // The fee is in the month of the competence, and the withheld taxes are in the month of the issue. A draft is in none.
    "CREATE FUNCTION guard_closed_month_invoice() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
            IF TG_OP = 'INSERT' THEN
                IF NEW.status <> 'emitida' THEN RETURN NEW; END IF;
            ELSIF NEW.status IS NOT DISTINCT FROM OLD.status THEN
                RETURN NEW;
            END IF;
            PERFORM refuse_closed_month(NEW.firm_id, NEW.competence_month);
            IF NEW.issued_on IS NOT NULL THEN PERFORM refuse_closed_month(NEW.firm_id, NEW.issued_on); END IF;
            RETURN NEW;
        END; $$",
    "CREATE TRIGGER invoices_closed_month BEFORE INSERT OR UPDATE ON invoices
        FOR EACH ROW EXECUTE FUNCTION guard_closed_month_invoice()",
    "CREATE FUNCTION guard_closed_month_account() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
            IF TG_OP = 'UPDATE' AND (NEW.opening_balance_cents, NEW.opened_on)
               IS NOT DISTINCT FROM (OLD.opening_balance_cents, OLD.opened_on) THEN
                RETURN NEW;
            END IF;
            IF NEW.opening_balance_cents <> 0 OR TG_OP = 'UPDATE' THEN
                PERFORM refuse_closed_month(NEW.firm_id, NEW.opened_on);
            END IF;
            IF TG_OP = 'UPDATE' THEN PERFORM refuse_closed_month(OLD.firm_id, OLD.opened_on); END IF;
            RETURN NEW;
        END; $$",
    "CREATE TRIGGER finance_accounts_closed_month BEFORE INSERT OR UPDATE ON finance_accounts
        FOR EACH ROW EXECUTE FUNCTION guard_closed_month_account()",
];

/// A pending line may still be matched, which changes no figure. What is reconciled or ignored stays, except for the
/// match with an entry of an open month or with a late correction, so that a wrong match can be undone.
const BANK: [&str; 5] = [
    // Replaces the function of 2026_12_01_001420: a match that a closed month keeps does not stop the reversal of its entry.
    "CREATE OR REPLACE FUNCTION bank_reconciliation_block_matched_reversal() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
            IF NEW.reverses_entry_id IS NOT NULL THEN
                PERFORM 1 FROM finance_entries WHERE firm_id = NEW.firm_id AND id = NEW.reverses_entry_id FOR UPDATE;
            END IF;
            IF NEW.reverses_entry_id IS NOT NULL AND EXISTS (
                SELECT 1 FROM bank_reconciliation_matches m
                JOIN bank_statement_lines l ON l.firm_id = m.firm_id AND l.id = m.line_id
                WHERE m.firm_id = NEW.firm_id AND m.entry_id = NEW.reverses_entry_id AND m.unmatched_at IS NULL
                  AND NOT finance_month_is_closed(m.firm_id, l.posted_on)
            ) THEN RAISE EXCEPTION 'unmatch the bank statement line before reversing this entry'; END IF;
            RETURN NEW;
        END; $$",
    "CREATE FUNCTION guard_closed_month_unmatch() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
            IF NOT EXISTS (SELECT 1 FROM finance_entries WHERE firm_id = NEW.firm_id AND id = NEW.entry_id
                           AND (corrects_month IS NOT NULL OR NOT finance_month_is_closed(firm_id, occurred_on))) THEN
                PERFORM refuse_closed_month(NEW.firm_id, (SELECT posted_on FROM bank_statement_lines
                    WHERE firm_id = NEW.firm_id AND id = NEW.line_id));
            END IF;
            RETURN NEW;
        END; $$",
    "CREATE TRIGGER bank_reconciliation_matches_closed_month BEFORE UPDATE ON bank_reconciliation_matches
        FOR EACH ROW EXECUTE FUNCTION guard_closed_month_unmatch()",
    "CREATE FUNCTION guard_closed_month_line() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
            IF NEW.status IS DISTINCT FROM OLD.status AND 'ignorado' IN (NEW.status, OLD.status) THEN
                PERFORM refuse_closed_month(NEW.firm_id, NEW.posted_on);
            END IF;
            RETURN NEW;
        END; $$",
    "CREATE TRIGGER bank_statement_lines_closed_month BEFORE UPDATE ON bank_statement_lines
        FOR EACH ROW EXECUTE FUNCTION guard_closed_month_line()",
];

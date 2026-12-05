//! Budgets, accountant exports and financial document retention (#50).
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE firms ADD COLUMN finance_tax_proceeding_open BOOLEAN NOT NULL DEFAULT FALSE",
        "ALTER TABLE firms ADD COLUMN finance_tax_proceeding_note_encrypted TEXT",
        "ALTER TABLE firms ADD COLUMN finance_tax_proceeding_updated_by BIGINT REFERENCES users(id) ON DELETE SET NULL",
        "ALTER TABLE contacts ADD COLUMN contract_mandate_ended_on DATE",
        "CREATE TABLE finance_budgets (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            year SMALLINT NOT NULL CHECK (year BETWEEN 1900 AND 2200),
            created_by BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            UNIQUE (firm_id, year),
            FOREIGN KEY (firm_id, created_by) REFERENCES firm_user(firm_id, id) ON DELETE RESTRICT
        )",
        "CREATE TABLE finance_budget_lines (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL,
            budget_id BIGINT NOT NULL,
            category_id BIGINT NOT NULL,
            month SMALLINT NOT NULL CHECK (month BETWEEN 1 AND 12),
            planned_cents BIGINT NOT NULL CHECK (planned_cents >= 0),
            UNIQUE (firm_id, id),
            UNIQUE (firm_id, budget_id, category_id, month),
            FOREIGN KEY (firm_id, budget_id) REFERENCES finance_budgets(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, category_id) REFERENCES finance_categories(firm_id, id) ON DELETE RESTRICT
        )",
        "CREATE INDEX finance_budget_lines_report ON finance_budget_lines (firm_id, budget_id, month, category_id)",
        "CREATE FUNCTION finance_budget_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP = 'DELETE' THEN RAISE EXCEPTION 'finance budgets are retained'; END IF;
                RETURN COALESCE(NEW, OLD);
            END; $$",
        "CREATE TRIGGER finance_budgets_guard BEFORE UPDATE OR DELETE ON finance_budgets
            FOR EACH ROW EXECUTE FUNCTION finance_budget_guard()",
        "CREATE TRIGGER finance_budget_lines_guard BEFORE UPDATE OR DELETE ON finance_budget_lines
            FOR EACH ROW EXECUTE FUNCTION finance_budget_guard()",
        "CREATE FUNCTION finance_budget_no_truncate() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN RAISE EXCEPTION 'finance budgets are retained'; END; $$",
        "CREATE TRIGGER finance_budgets_no_truncate BEFORE TRUNCATE ON finance_budgets
            FOR EACH STATEMENT EXECUTE FUNCTION finance_budget_no_truncate()",
        "CREATE TRIGGER finance_budget_lines_no_truncate BEFORE TRUNCATE ON finance_budget_lines
            FOR EACH STATEMENT EXECUTE FUNCTION finance_budget_no_truncate()",
        "CREATE OR REPLACE FUNCTION case_expense_receipts_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE current_status TEXT; proceeding_open BOOLEAN; fresh_correction BOOLEAN; retention_elapsed BOOLEAN;
            BEGIN
                IF TG_OP = 'DELETE' THEN
                    SELECT status INTO current_status FROM case_expenses WHERE firm_id=OLD.firm_id AND id=OLD.expense_id;
                    SELECT finance_tax_proceeding_open INTO proceeding_open FROM firms WHERE id=OLD.firm_id;
                    fresh_correction := current_status='registrada' AND OLD.created_at >= now()-interval '24 hours'
                       AND NOT EXISTS (SELECT 1 FROM case_expense_title_links WHERE firm_id=OLD.firm_id AND expense_id=OLD.expense_id)
                       AND NOT EXISTS (SELECT 1 FROM case_expense_opponent_reimbursements WHERE firm_id=OLD.firm_id AND expense_id=OLD.expense_id);
                    retention_elapsed := current_date > (make_date(EXTRACT(YEAR FROM (OLD.created_at AT TIME ZONE 'America/Sao_Paulo'))::int+6,1,1)-1);
                    IF proceeding_open IS TRUE OR NOT (fresh_correction OR retention_elapsed)
                    THEN RAISE EXCEPTION 'receipt is protected by its retention period'; END IF;
                    RETURN OLD;
                END IF;
                IF current_setting('actaz.case_expense_key_rotation', true) = 'on'
                   AND (to_jsonb(NEW) - 'original_name_encrypted' - 'data_key_encrypted') =
                       (to_jsonb(OLD) - 'original_name_encrypted' - 'data_key_encrypted') THEN RETURN NEW; END IF;
                RAISE EXCEPTION 'expense receipt metadata is immutable';
            END;
        $$",
        "CREATE OR REPLACE FUNCTION finance_tax_proceeding_note_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NEW.finance_tax_proceeding_open AND length(btrim(COALESCE(NEW.finance_tax_proceeding_note_encrypted,''))) = 0
                THEN RAISE EXCEPTION 'an open tax proceeding requires a note'; END IF;
                IF NOT NEW.finance_tax_proceeding_open THEN NEW.finance_tax_proceeding_note_encrypted := NULL; END IF;
                RETURN NEW;
            END; $$",
        "CREATE TRIGGER firms_finance_tax_proceeding_guard BEFORE INSERT OR UPDATE OF finance_tax_proceeding_open, finance_tax_proceeding_note_encrypted
            ON firms FOR EACH ROW EXECUTE FUNCTION finance_tax_proceeding_note_guard()",
        "CREATE FUNCTION finance_tax_proceeding_invoice_delete_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF OLD.status='rascunho' AND EXISTS (SELECT 1 FROM firms WHERE id=OLD.firm_id AND finance_tax_proceeding_open)
                THEN RAISE EXCEPTION 'invoice deletion is suspended during tax proceeding'; END IF;
                RETURN OLD;
            END; $$",
        "CREATE TRIGGER finance_tax_proceeding_invoice_delete_guard BEFORE DELETE ON invoices
            FOR EACH ROW EXECUTE FUNCTION finance_tax_proceeding_invoice_delete_guard()",
        "CREATE FUNCTION finance_tax_proceeding_invoice_item_delete_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF EXISTS (SELECT 1 FROM invoices i JOIN firms f ON f.id=i.firm_id
                    WHERE i.firm_id=OLD.firm_id AND i.id=OLD.invoice_id AND i.status='rascunho' AND f.finance_tax_proceeding_open)
                THEN RAISE EXCEPTION 'invoice item deletion is suspended during tax proceeding'; END IF;
                RETURN OLD;
            END; $$",
        "CREATE TRIGGER finance_tax_proceeding_invoice_item_delete_guard BEFORE DELETE ON invoice_items
            FOR EACH ROW EXECUTE FUNCTION finance_tax_proceeding_invoice_item_delete_guard()",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

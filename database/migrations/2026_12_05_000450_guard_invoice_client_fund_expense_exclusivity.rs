//! Prevent an expense from being billed and retained in a client-fund statement (#145/#134).
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE case_expenses ADD COLUMN client_fund_statement_id BIGINT",
        "ALTER TABLE case_expenses ADD CONSTRAINT case_expenses_client_fund_statement_fk FOREIGN KEY (firm_id,client_fund_statement_id) REFERENCES client_fund_statements(firm_id,id) ON DELETE RESTRICT",
        "SELECT set_config('actaz.case_expense_state','on',true)",
        "UPDATE case_expenses e SET client_fund_statement_id=active.statement_id FROM (
            SELECT se.firm_id,se.expense_id,min(se.statement_id) AS statement_id
            FROM client_fund_statement_expenses se JOIN client_fund_statements s ON s.firm_id=se.firm_id AND s.id=se.statement_id
            WHERE NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals r WHERE r.firm_id=s.firm_id AND r.statement_id=s.id)
            GROUP BY se.firm_id,se.expense_id
        ) active WHERE e.firm_id=active.firm_id AND e.id=active.expense_id AND e.invoice_id IS NULL",
        "SELECT set_config('actaz.case_expense_state','off',true)",
        "CREATE INDEX case_expenses_client_fund_statement ON case_expenses(firm_id,client_fund_statement_id) WHERE client_fund_statement_id IS NOT NULL",
        "CREATE FUNCTION case_expense_outstanding_cents(p_firm_id BIGINT,p_expense_id BIGINT) RETURNS BIGINT LANGUAGE sql STABLE AS $$
            SELECT COALESCE((
                SELECT CASE WHEN l.title_id IS NOT NULL THEN
                    CASE WHEN t.status IN ('aberto','parcial') THEN GREATEST(l.allocation_cents-COALESCE((
                        SELECT sum(a.amount_cents) FROM case_expense_settlement_allocations a
                        JOIN finance_title_settlements s ON s.firm_id=a.firm_id AND s.id=a.settlement_id
                        WHERE a.firm_id=e.firm_id AND a.title_id=l.title_id AND a.expense_id=e.id AND s.reversed_by_entry_id IS NULL
                    ),0),0) ELSE 0 END
                ELSE GREATEST(e.amount_cents-COALESCE((
                    SELECT sum(op.firm_cents) FROM case_expense_opponent_reimbursements op
                    WHERE op.firm_id=e.firm_id AND op.expense_id=e.id AND op.firm_entry_id IS NOT NULL
                      AND NOT EXISTS(SELECT 1 FROM finance_entries rev WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id)
                ),0),0) END
                FROM case_expenses e
                LEFT JOIN case_expense_title_links l ON l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active
                LEFT JOIN finance_titles t ON t.firm_id=l.firm_id AND t.id=l.title_id
                WHERE e.firm_id=p_firm_id AND e.id=p_expense_id
            ),0)::bigint
        $$",
        "CREATE OR REPLACE FUNCTION enforce_client_fund_expense_statement_once() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE reserved_invoice_id BIGINT; reserved_statement_id BIGINT; updated_rows BIGINT;
            BEGIN
                SELECT invoice_id,client_fund_statement_id INTO reserved_invoice_id,reserved_statement_id FROM case_expenses
                    WHERE firm_id=NEW.firm_id AND id=NEW.expense_id FOR UPDATE;
                IF NOT FOUND THEN RAISE EXCEPTION 'case expense not found'; END IF;
                IF reserved_invoice_id IS NOT NULL THEN
                    RAISE EXCEPTION 'case expense is reserved by a live invoice';
                END IF;
                IF reserved_statement_id IS NOT NULL THEN
                    RAISE EXCEPTION 'case expense is already reserved by an active client fund statement';
                END IF;
                IF EXISTS(SELECT 1 FROM client_fund_statement_reversals r WHERE r.firm_id=NEW.firm_id AND r.statement_id=NEW.statement_id) THEN
                    RAISE EXCEPTION 'cannot allocate an expense to a reversed client fund statement';
                END IF;
                IF EXISTS(SELECT 1 FROM client_fund_statement_expenses e
                    JOIN client_fund_statements s ON s.firm_id=e.firm_id AND s.id=e.statement_id
                    WHERE e.firm_id=NEW.firm_id AND e.expense_id=NEW.expense_id
                      AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals r WHERE r.firm_id=s.firm_id AND r.statement_id=s.id)) THEN
                    RAISE EXCEPTION 'case expense is already allocated to an active client fund statement';
                END IF;
                PERFORM set_config('actaz.case_expense_state','on',true);
                PERFORM set_config('actaz.case_expense_client_fund','on',true);
                UPDATE case_expenses SET client_fund_statement_id=NEW.statement_id
                    WHERE firm_id=NEW.firm_id AND id=NEW.expense_id AND invoice_id IS NULL AND client_fund_statement_id IS NULL;
                GET DIAGNOSTICS updated_rows = ROW_COUNT;
                PERFORM set_config('actaz.case_expense_client_fund','off',true);
                PERFORM set_config('actaz.case_expense_state','off',true);
                IF updated_rows=0 THEN RAISE EXCEPTION 'case expense reservation changed'; END IF;
                RETURN NEW;
            END $$",
        "CREATE FUNCTION guard_case_expense_client_fund_statement() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NEW.invoice_id IS NOT NULL THEN
                    IF NEW.client_fund_statement_id IS NOT NULL THEN
                        RAISE EXCEPTION 'an expense cannot be reserved by an invoice and statement';
                    END IF;
                    IF TG_OP='UPDATE' AND OLD.client_fund_statement_id IS NOT NULL THEN
                        RAISE EXCEPTION 'case expense is allocated to an active client fund statement';
                    END IF;
                    IF EXISTS(SELECT 1 FROM client_fund_statement_expenses se
                        JOIN client_fund_statements s ON s.firm_id=se.firm_id AND s.id=se.statement_id
                        WHERE se.firm_id=NEW.firm_id AND se.expense_id=NEW.id
                          AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)) THEN
                        RAISE EXCEPTION 'case expense is allocated to an active client fund statement';
                    END IF;
                END IF;
                RETURN NEW;
            END $$",
        "CREATE TRIGGER case_expense_client_fund_invoice_guard BEFORE INSERT OR UPDATE OF invoice_id ON case_expenses
            FOR EACH ROW EXECUTE FUNCTION guard_case_expense_client_fund_statement()",
        "CREATE FUNCTION guard_case_expense_client_fund_pointer_change() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NEW.client_fund_statement_id IS DISTINCT FROM OLD.client_fund_statement_id
                   AND current_setting('actaz.case_expense_client_fund',true) IS DISTINCT FROM 'on' THEN
                    RAISE EXCEPTION 'client fund expense reservation is managed by statement allocation';
                END IF;
                RETURN NEW;
            END $$",
        "CREATE TRIGGER case_expense_client_fund_pointer_guard BEFORE UPDATE OF client_fund_statement_id ON case_expenses
            FOR EACH ROW EXECUTE FUNCTION guard_case_expense_client_fund_pointer_change()",
        "CREATE FUNCTION assert_case_expense_client_fund_statement(p_firm_id BIGINT,p_expense_id BIGINT) RETURNS void LANGUAGE plpgsql AS $$
            DECLARE reserved_statement_id BIGINT; active_count BIGINT; active_statement_id BIGINT;
            BEGIN
                SELECT client_fund_statement_id INTO reserved_statement_id FROM case_expenses WHERE firm_id=p_firm_id AND id=p_expense_id;
                IF NOT FOUND THEN RETURN; END IF;
                SELECT count(*),min(se.statement_id) INTO active_count,active_statement_id
                    FROM client_fund_statement_expenses se JOIN client_fund_statements s ON s.firm_id=se.firm_id AND s.id=se.statement_id
                    WHERE se.firm_id=p_firm_id AND se.expense_id=p_expense_id
                      AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals r WHERE r.firm_id=s.firm_id AND r.statement_id=s.id);
                IF (reserved_statement_id IS NULL AND active_count<>0)
                   OR (reserved_statement_id IS NOT NULL AND (active_count<>1 OR active_statement_id IS DISTINCT FROM reserved_statement_id)) THEN
                    RAISE EXCEPTION 'client fund statement expense reservation and allocation must agree';
                END IF;
            END $$",
        "CREATE FUNCTION check_case_expense_client_fund_from_expense() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                PERFORM assert_case_expense_client_fund_statement(NEW.firm_id,NEW.id);
                RETURN NULL;
            END $$",
        "CREATE CONSTRAINT TRIGGER case_expense_client_fund_reservation_agreement AFTER INSERT OR UPDATE ON case_expenses
            DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_case_expense_client_fund_from_expense()",
        "CREATE FUNCTION check_case_expense_client_fund_from_statement_expense() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                PERFORM assert_case_expense_client_fund_statement(NEW.firm_id,NEW.expense_id);
                RETURN NULL;
            END $$",
        "CREATE CONSTRAINT TRIGGER client_fund_expense_reservation_agreement AFTER INSERT ON client_fund_statement_expenses
            DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_case_expense_client_fund_from_statement_expense()",
        "CREATE FUNCTION release_client_fund_expense_reservations() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE expense_link RECORD;
            BEGIN
                PERFORM set_config('actaz.case_expense_state','on',true);
                PERFORM set_config('actaz.case_expense_client_fund','on',true);
                FOR expense_link IN SELECT expense_id FROM client_fund_statement_expenses
                    WHERE firm_id=NEW.firm_id AND statement_id=NEW.statement_id ORDER BY expense_id
                LOOP
                    UPDATE case_expenses SET client_fund_statement_id=NULL
                        WHERE firm_id=NEW.firm_id AND id=expense_link.expense_id AND client_fund_statement_id=NEW.statement_id;
                END LOOP;
                PERFORM set_config('actaz.case_expense_client_fund','off',true);
                PERFORM set_config('actaz.case_expense_state','off',true);
                RETURN NEW;
            END $$",
        "CREATE TRIGGER client_fund_statement_reversal_releases_expenses AFTER INSERT ON client_fund_statement_reversals
            FOR EACH ROW EXECUTE FUNCTION release_client_fund_expense_reservations()",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

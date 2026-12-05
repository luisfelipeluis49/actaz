use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE client_fund_statement_items RENAME COLUMN net_entry_id TO payout_entry_id",
        "DROP INDEX client_fund_item_receipt_net_entry",
        "CREATE UNIQUE INDEX client_fund_item_receipt_payout_entry ON client_fund_statement_items(firm_id,payout_entry_id) WHERE payout_entry_id IS NOT NULL",
        "ALTER TABLE client_fund_statement_expenses DROP CONSTRAINT client_fund_statement_expenses_firm_id_expense_id_key",
        "ALTER TABLE client_fund_statement_expenses ADD COLUMN previous_status TEXT NOT NULL DEFAULT 'registrada' CHECK(previous_status IN ('registrada','em_reembolso'))",
        "ALTER TABLE client_fund_statement_expenses ADD COLUMN previous_funding_state TEXT NOT NULL DEFAULT 'adiantada_escritorio_pendente' CHECK(previous_funding_state='adiantada_escritorio_pendente')",
        "CREATE TABLE client_fund_statement_reversals (
            id BIGSERIAL PRIMARY KEY, firm_id BIGINT NOT NULL, statement_id BIGINT NOT NULL,
            reversed_on DATE NOT NULL, reason_encrypted TEXT NOT NULL,
            created_by BIGINT NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE(firm_id,id), UNIQUE(firm_id,statement_id),
            FOREIGN KEY(firm_id,statement_id) REFERENCES client_fund_statements(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,created_by) REFERENCES firm_user(firm_id,id) ON DELETE RESTRICT
        )",
        "CREATE TABLE client_fund_receipt_reversals (
            id BIGSERIAL PRIMARY KEY, firm_id BIGINT NOT NULL, receipt_id BIGINT NOT NULL,
            reversal_entry_id BIGINT NOT NULL, reversed_on DATE NOT NULL,
            reason_encrypted TEXT NOT NULL,
            created_by BIGINT NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE(firm_id,id), UNIQUE(firm_id,receipt_id), UNIQUE(firm_id,reversal_entry_id),
            FOREIGN KEY(firm_id,receipt_id) REFERENCES client_fund_receipts(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,reversal_entry_id) REFERENCES finance_entries(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,created_by) REFERENCES firm_user(firm_id,id) ON DELETE RESTRICT
        )",
        "CREATE TRIGGER client_fund_statement_reversals_immutable BEFORE UPDATE OR DELETE ON client_fund_statement_reversals FOR EACH ROW EXECUTE FUNCTION guard_client_fund_immutable()",
        "CREATE TRIGGER client_fund_statement_reversals_no_truncate BEFORE TRUNCATE ON client_fund_statement_reversals FOR EACH STATEMENT EXECUTE FUNCTION guard_client_fund_immutable()",
        "CREATE TRIGGER client_fund_receipt_reversals_immutable BEFORE UPDATE OR DELETE ON client_fund_receipt_reversals FOR EACH ROW EXECUTE FUNCTION guard_client_fund_immutable()",
        "CREATE TRIGGER client_fund_receipt_reversals_no_truncate BEFORE TRUNCATE ON client_fund_receipt_reversals FOR EACH STATEMENT EXECUTE FUNCTION guard_client_fund_immutable()",
        "CREATE FUNCTION enforce_client_fund_expense_statement_once() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                PERFORM 1 FROM case_expenses WHERE firm_id=NEW.firm_id AND id=NEW.expense_id FOR UPDATE;
                IF NOT FOUND THEN RAISE EXCEPTION 'case expense not found'; END IF;
                IF EXISTS(SELECT 1 FROM client_fund_statement_expenses e
                    JOIN client_fund_statements s ON s.firm_id=e.firm_id AND s.id=e.statement_id
                    WHERE e.firm_id=NEW.firm_id AND e.expense_id=NEW.expense_id
                      AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals r WHERE r.firm_id=s.firm_id AND r.statement_id=s.id)) THEN
                    RAISE EXCEPTION 'case expense is already allocated to an active client fund statement';
                END IF;
                RETURN NEW;
            END $$",
        "CREATE TRIGGER client_fund_expense_statement_once BEFORE INSERT ON client_fund_statement_expenses FOR EACH ROW EXECUTE FUNCTION enforce_client_fund_expense_statement_once()",
        "CREATE FUNCTION enforce_client_fund_allocation_limit() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE receipt_gross BIGINT; already_allocated BIGINT;
            BEGIN
                SELECT gross_cents INTO receipt_gross FROM client_fund_receipts
                    WHERE firm_id=NEW.firm_id AND id=NEW.receipt_id FOR UPDATE;
                IF receipt_gross IS NULL THEN RAISE EXCEPTION 'client fund receipt not found'; END IF;
                IF EXISTS(SELECT 1 FROM client_fund_receipt_reversals WHERE firm_id=NEW.firm_id AND receipt_id=NEW.receipt_id) THEN
                    RAISE EXCEPTION 'client fund receipt is reversed';
                END IF;
                SELECT COALESCE(sum(i.gross_cents),0) INTO already_allocated
                    FROM client_fund_statement_items i
                    JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
                    WHERE i.firm_id=NEW.firm_id AND i.receipt_id=NEW.receipt_id
                      AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id);
                IF already_allocated + NEW.gross_cents > receipt_gross THEN
                    RAISE EXCEPTION 'client fund receipt allocations exceed receipt amount';
                END IF;
                RETURN NEW;
            END $$",
        "CREATE TRIGGER client_fund_allocation_limit BEFORE INSERT ON client_fund_statement_items FOR EACH ROW EXECUTE FUNCTION enforce_client_fund_allocation_limit()",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

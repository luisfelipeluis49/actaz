//! Bank statement imports and append-only reconciliation history for issue #49.
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "CREATE TABLE bank_statement_imports (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            account_id BIGINT NOT NULL,
            period_from DATE NOT NULL,
            period_to DATE NOT NULL,
            file_kind TEXT NOT NULL CHECK (file_kind IN ('ofx_sgml', 'ofx_xml', 'csv')),
            line_count INTEGER NOT NULL CHECK (line_count BETWEEN 1 AND 5000),
            closing_balance_cents BIGINT,
            closing_balance_date DATE,
            created_by BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            FOREIGN KEY (firm_id, account_id) REFERENCES finance_accounts(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, created_by) REFERENCES firm_user(firm_id, id) ON DELETE RESTRICT,
            CHECK (period_from <= period_to),
            CHECK ((closing_balance_cents IS NULL) = (closing_balance_date IS NULL))
        )",
        "CREATE INDEX bank_statement_imports_account_period
            ON bank_statement_imports (firm_id, account_id, period_from, period_to)",
        "CREATE FUNCTION bank_statement_import_account_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NOT EXISTS (SELECT 1 FROM finance_accounts WHERE firm_id = NEW.firm_id AND id = NEW.account_id AND active) THEN
                    RAISE EXCEPTION 'bank statement import requires an active account';
                END IF;
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER bank_statement_imports_account_guard BEFORE INSERT ON bank_statement_imports
            FOR EACH ROW EXECUTE FUNCTION bank_statement_import_account_guard()",
        "CREATE TABLE bank_statement_lines (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            import_id BIGINT NOT NULL,
            account_id BIGINT NOT NULL,
            posted_on DATE NOT NULL,
            amount_cents BIGINT NOT NULL CHECK (amount_cents <> 0),
            bank_txn_id TEXT NOT NULL CHECK (length(bank_txn_id) BETWEEN 1 AND 255),
            memo_encrypted TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'pendente' CHECK (status IN ('pendente','conciliado','ignorado')),
            ignored_reason VARCHAR(160),
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            UNIQUE (firm_id, account_id, bank_txn_id),
            FOREIGN KEY (firm_id, import_id) REFERENCES bank_statement_imports(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, account_id) REFERENCES finance_accounts(firm_id, id) ON DELETE RESTRICT,
            CHECK ((status = 'ignorado') = (ignored_reason IS NOT NULL)),
            CHECK (ignored_reason IS NULL OR length(btrim(ignored_reason)) BETWEEN 1 AND 160)
        )",
        "CREATE INDEX bank_statement_lines_pending
            ON bank_statement_lines (firm_id, account_id, posted_on, id) WHERE status = 'pendente'",
        "CREATE FUNCTION bank_statement_line_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP = 'DELETE' THEN RAISE EXCEPTION 'bank statement lines are retained'; END IF;
                IF TG_OP = 'UPDATE' AND (
                    NEW.firm_id IS DISTINCT FROM OLD.firm_id OR NEW.import_id IS DISTINCT FROM OLD.import_id
                    OR NEW.account_id IS DISTINCT FROM OLD.account_id OR NEW.posted_on IS DISTINCT FROM OLD.posted_on
                    OR NEW.amount_cents IS DISTINCT FROM OLD.amount_cents OR NEW.bank_txn_id IS DISTINCT FROM OLD.bank_txn_id
                    OR NEW.created_at IS DISTINCT FROM OLD.created_at
                ) THEN RAISE EXCEPTION 'bank statement lines are immutable'; END IF;
                IF TG_OP = 'UPDATE' AND NEW.memo_encrypted IS DISTINCT FROM OLD.memo_encrypted
                    AND current_setting('actaz.bank_statement_memo_rotation', true) IS DISTINCT FROM 'on' THEN
                    RAISE EXCEPTION 'bank statement memos are immutable outside key rotation';
                END IF;
                IF TG_OP = 'INSERT' AND (NEW.status <> 'pendente' OR NEW.ignored_reason IS NOT NULL OR NOT EXISTS (
                    SELECT 1 FROM finance_accounts a JOIN bank_statement_imports i
                    ON i.firm_id = a.firm_id AND i.account_id = a.id
                    WHERE a.firm_id = NEW.firm_id AND a.id = NEW.account_id AND a.active AND i.id = NEW.import_id
                )) THEN RAISE EXCEPTION 'bank statement import requires an active account and pending lines'; END IF;
                IF TG_OP = 'UPDATE' AND NEW.status IS DISTINCT FROM OLD.status AND NOT (
                    (OLD.status = 'pendente' AND NEW.status IN ('ignorado', 'conciliado'))
                    OR (OLD.status = 'ignorado' AND NEW.status = 'pendente')
                    OR (OLD.status = 'conciliado' AND NEW.status = 'pendente'
                        AND NOT EXISTS (SELECT 1 FROM bank_reconciliation_matches
                            WHERE firm_id = OLD.firm_id AND line_id = OLD.id AND unmatched_at IS NULL))
                ) THEN RAISE EXCEPTION 'invalid bank statement line status transition'; END IF;
                IF TG_OP = 'UPDATE' AND NEW.status = 'conciliado' AND NOT EXISTS (
                    SELECT 1 FROM bank_reconciliation_matches WHERE firm_id = NEW.firm_id
                    AND line_id = NEW.id AND unmatched_at IS NULL
                ) THEN RAISE EXCEPTION 'a line can be reconciled only by an active match'; END IF;
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER bank_statement_lines_guard BEFORE UPDATE OR DELETE OR INSERT ON bank_statement_lines
            FOR EACH ROW EXECUTE FUNCTION bank_statement_line_guard()",
        "CREATE TABLE bank_reconciliation_matches (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            account_id BIGINT NOT NULL,
            line_id BIGINT NOT NULL,
            entry_id BIGINT NOT NULL,
            matched_by BIGINT NOT NULL,
            matched_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            unmatched_by BIGINT,
            unmatched_at TIMESTAMPTZ,
            UNIQUE (firm_id, id),
            FOREIGN KEY (firm_id, account_id) REFERENCES finance_accounts(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, line_id) REFERENCES bank_statement_lines(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, entry_id) REFERENCES finance_entries(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, matched_by) REFERENCES firm_user(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, unmatched_by) REFERENCES firm_user(firm_id, id) ON DELETE RESTRICT,
            CHECK ((unmatched_by IS NULL) = (unmatched_at IS NULL))
        )",
        "CREATE UNIQUE INDEX bank_reconciliation_active_line_unique
            ON bank_reconciliation_matches (firm_id, line_id) WHERE unmatched_at IS NULL",
        "CREATE UNIQUE INDEX bank_reconciliation_active_entry_unique
            ON bank_reconciliation_matches (firm_id, entry_id) WHERE unmatched_at IS NULL",
        "CREATE INDEX bank_reconciliation_history ON bank_reconciliation_matches (firm_id, line_id, matched_at)",
        "CREATE FUNCTION bank_reconciliation_match_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE line bank_statement_lines%ROWTYPE; entry finance_entries%ROWTYPE;
            BEGIN
                IF TG_OP = 'DELETE' THEN RAISE EXCEPTION 'reconciliation matches are append-only'; END IF;
                IF TG_OP = 'UPDATE' THEN
                    IF OLD.unmatched_at IS NOT NULL OR NEW.unmatched_at IS NULL OR NEW.unmatched_by IS NULL
                       OR NEW.firm_id IS DISTINCT FROM OLD.firm_id OR NEW.account_id IS DISTINCT FROM OLD.account_id
                       OR NEW.line_id IS DISTINCT FROM OLD.line_id OR NEW.entry_id IS DISTINCT FROM OLD.entry_id
                       OR NEW.matched_by IS DISTINCT FROM OLD.matched_by OR NEW.matched_at IS DISTINCT FROM OLD.matched_at THEN
                        RAISE EXCEPTION 'only one unmatch transition is allowed';
                    END IF;
                    UPDATE bank_statement_lines SET status = 'pendente' WHERE firm_id = OLD.firm_id AND id = OLD.line_id;
                    RETURN NEW;
                END IF;
                SELECT * INTO line FROM bank_statement_lines WHERE firm_id = NEW.firm_id AND id = NEW.line_id;
                SELECT * INTO entry FROM finance_entries WHERE firm_id = NEW.firm_id AND id = NEW.entry_id;
                IF line.id IS NULL OR entry.id IS NULL OR line.account_id <> NEW.account_id
                   OR entry.account_id <> NEW.account_id OR line.amount_cents = 0
                   OR abs(line.amount_cents) <> entry.amount_cents
                   OR (line.amount_cents > 0) <> (entry.direction = 'entrada')
                   OR line.status <> 'pendente'
                   OR EXISTS (SELECT 1 FROM finance_entries r WHERE r.firm_id = entry.firm_id AND r.reverses_entry_id = entry.id)
                   OR entry.reverses_entry_id IS NOT NULL THEN
                    RAISE EXCEPTION 'reconciliation match must have the same account, direction and amount and an unreversed entry';
                END IF;
                UPDATE bank_statement_lines SET status = 'conciliado' WHERE firm_id = NEW.firm_id AND id = NEW.line_id;
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER bank_reconciliation_matches_guard AFTER INSERT OR UPDATE OR DELETE ON bank_reconciliation_matches
            FOR EACH ROW EXECUTE FUNCTION bank_reconciliation_match_guard()",
        "CREATE FUNCTION bank_reconciliation_block_matched_reversal() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NEW.reverses_entry_id IS NOT NULL THEN
                    PERFORM 1 FROM finance_entries WHERE firm_id = NEW.firm_id AND id = NEW.reverses_entry_id FOR UPDATE;
                END IF;
                IF NEW.reverses_entry_id IS NOT NULL AND EXISTS (
                    SELECT 1 FROM bank_reconciliation_matches WHERE firm_id = NEW.firm_id
                    AND entry_id = NEW.reverses_entry_id AND unmatched_at IS NULL
                ) THEN RAISE EXCEPTION 'unmatch the bank statement line before reversing this entry'; END IF;
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER bank_reconciliation_block_reversal BEFORE INSERT ON finance_entries
            FOR EACH ROW EXECUTE FUNCTION bank_reconciliation_block_matched_reversal()",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

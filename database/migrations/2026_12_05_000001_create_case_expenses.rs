use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "CREATE TABLE case_expenses (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            legal_case_id BIGINT NOT NULL,
            incurred_on DATE NOT NULL,
            amount_cents BIGINT NOT NULL CHECK (amount_cents > 0),
            category_id BIGINT NOT NULL,
            description_encrypted TEXT NOT NULL,
            supplier_encrypted TEXT,
            reimbursable BOOLEAN NOT NULL DEFAULT FALSE,
            funding_state TEXT NOT NULL CHECK (funding_state IN (
                'paga_pelo_cliente','adiantada_escritorio_pendente','adiantada_escritorio_ja_reembolsada')),
            status TEXT NOT NULL DEFAULT 'registrada' CHECK (status IN (
                'registrada','em_reembolso','reembolsada','cancelada')),
            paid_on DATE,
            cancellation_reason VARCHAR(160),
            created_by BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            FOREIGN KEY (firm_id, legal_case_id) REFERENCES legal_cases(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, category_id) REFERENCES finance_categories(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, created_by) REFERENCES firm_user(firm_id, id) ON DELETE RESTRICT,
            CHECK ((status = 'cancelada') = (cancellation_reason IS NOT NULL)),
            CHECK (status <> 'em_reembolso' OR reimbursable),
            CHECK (status <> 'em_reembolso' OR funding_state = 'adiantada_escritorio_pendente'),
            CHECK (funding_state = 'paga_pelo_cliente' OR paid_on IS NOT NULL)
        )",
        "CREATE INDEX case_expenses_case ON case_expenses (firm_id, legal_case_id, incurred_on DESC, id DESC)",
        "CREATE INDEX case_expenses_status ON case_expenses (firm_id, status, incurred_on DESC, id DESC)",
        "CREATE TABLE case_expense_receipts (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL,
            expense_id BIGINT NOT NULL,
            storage_key TEXT NOT NULL,
            sha256 CHAR(64) NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
            size_bytes BIGINT NOT NULL CHECK (size_bytes BETWEEN 1 AND 10485760),
            mime_type TEXT NOT NULL CHECK (mime_type IN ('application/pdf','image/jpeg','image/png')),
            original_name_encrypted TEXT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            UNIQUE (firm_id, storage_key),
            FOREIGN KEY (firm_id, expense_id) REFERENCES case_expenses(firm_id, id) ON DELETE RESTRICT
        )",
        "CREATE TABLE case_expense_payment_links (
            firm_id BIGINT NOT NULL,
            expense_id BIGINT NOT NULL,
            entry_id BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            PRIMARY KEY (firm_id, entry_id),
            UNIQUE (firm_id, expense_id, entry_id),
            FOREIGN KEY (firm_id, expense_id) REFERENCES case_expenses(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, entry_id) REFERENCES finance_entries(firm_id, id) ON DELETE RESTRICT
        )",
        "CREATE INDEX case_expense_payment_links_expense ON case_expense_payment_links (firm_id, expense_id, entry_id)",
        "CREATE FUNCTION case_expense_payment_links_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN RAISE EXCEPTION 'expense payment links are immutable'; END;
        $$",
        "CREATE TRIGGER case_expense_payment_links_guard BEFORE UPDATE OR DELETE ON case_expense_payment_links
            FOR EACH ROW EXECUTE FUNCTION case_expense_payment_links_guard()",
        "CREATE INDEX case_expense_receipts_expense ON case_expense_receipts (firm_id, expense_id, id)",
        "CREATE TABLE case_expense_title_links (
            firm_id BIGINT NOT NULL,
            expense_id BIGINT NOT NULL,
            title_id BIGINT NOT NULL,
            PRIMARY KEY (firm_id, expense_id),
            FOREIGN KEY (firm_id, expense_id) REFERENCES case_expenses(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, title_id) REFERENCES finance_titles(firm_id, id) ON DELETE RESTRICT
        )",
        "CREATE INDEX case_expense_title_links_title ON case_expense_title_links (firm_id, title_id)",
        "CREATE TABLE case_expense_opponent_reimbursements (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL,
            expense_id BIGINT NOT NULL,
            account_id BIGINT NOT NULL,
            amount_cents BIGINT NOT NULL CHECK (amount_cents > 0),
            received_on DATE NOT NULL,
            entry_id BIGINT NOT NULL,
            created_by BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            FOREIGN KEY (firm_id, expense_id) REFERENCES case_expenses(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, account_id) REFERENCES finance_accounts(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, entry_id) REFERENCES finance_entries(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, created_by) REFERENCES firm_user(firm_id, id) ON DELETE RESTRICT
        )",
        "CREATE INDEX case_expense_opponent_expense ON case_expense_opponent_reimbursements (firm_id, expense_id)",
        "CREATE FUNCTION case_expense_opponent_reimbursements_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN RAISE EXCEPTION 'opposing-party reimbursement records are immutable'; END;
        $$",
        "CREATE TRIGGER case_expense_opponent_reimbursements_guard
            BEFORE UPDATE OR DELETE ON case_expense_opponent_reimbursements
            FOR EACH ROW EXECUTE FUNCTION case_expense_opponent_reimbursements_guard()",
        "CREATE FUNCTION case_expenses_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP = 'DELETE' THEN RAISE EXCEPTION 'case expenses cannot be deleted'; END IF;
                IF current_setting('actaz.case_expense_key_rotation', true) = 'on'
                   AND (to_jsonb(NEW) - 'description_encrypted' - 'supplier_encrypted' - 'updated_at') =
                       (to_jsonb(OLD) - 'description_encrypted' - 'supplier_encrypted' - 'updated_at') THEN
                    RETURN NEW;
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
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER case_expenses_guard BEFORE UPDATE OR DELETE ON case_expenses
            FOR EACH ROW EXECUTE FUNCTION case_expenses_guard()",
        "CREATE FUNCTION case_expense_receipts_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE current_status TEXT;
            BEGIN
                IF TG_OP = 'DELETE' THEN
                    SELECT status INTO current_status FROM case_expenses
                    WHERE firm_id = OLD.firm_id AND id = OLD.expense_id;
                    IF current_status IN ('em_reembolso','reembolsada') THEN
                        RAISE EXCEPTION 'receipts cannot be deleted after reimbursement starts';
                    END IF;
                    RETURN OLD;
                END IF;
                IF current_setting('actaz.case_expense_key_rotation', true) = 'on'
                   AND (to_jsonb(NEW) - 'original_name_encrypted') = (to_jsonb(OLD) - 'original_name_encrypted') THEN
                    RETURN NEW;
                END IF;
                RAISE EXCEPTION 'expense receipt metadata is immutable';
            END;
        $$",
        "CREATE TRIGGER case_expense_receipts_guard BEFORE UPDATE OR DELETE ON case_expense_receipts
            FOR EACH ROW EXECUTE FUNCTION case_expense_receipts_guard()",
        "CREATE FUNCTION case_expense_reimbursement_status() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NEW.status = 'quitado' THEN
                    PERFORM set_config('actaz.case_expense_state', 'on', true);
                    UPDATE case_expenses SET status = 'reembolsada',
                        funding_state = CASE WHEN funding_state = 'adiantada_escritorio_pendente'
                            THEN 'adiantada_escritorio_ja_reembolsada' ELSE funding_state END,
                        updated_at = now()
                    WHERE firm_id = NEW.firm_id AND id IN (
                        SELECT expense_id FROM case_expense_title_links
                        WHERE firm_id = NEW.firm_id AND title_id = NEW.id
                    ) AND status = 'em_reembolso';
                    PERFORM set_config('actaz.case_expense_state', 'off', true);
                END IF;
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER case_expense_reimbursement_status AFTER UPDATE OF status ON finance_titles
            FOR EACH ROW WHEN (NEW.status IS DISTINCT FROM OLD.status)
            EXECUTE FUNCTION case_expense_reimbursement_status()",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

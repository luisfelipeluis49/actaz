//! Finance schema for rules 8, 20 (data model), 21 and 22.
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE firms ADD COLUMN legal_form TEXT NOT NULL DEFAULT 'sociedade'
            CHECK (legal_form IN ('autonomo_pf', 'sociedade', 'sociedade_unipessoal'))",
        "ALTER TABLE firms ADD COLUMN tax_regime TEXT NOT NULL DEFAULT 'simples_nacional'
            CHECK (tax_regime IN ('simples_nacional', 'lucro_presumido', 'lucro_real', 'carne_leao'))",
        "ALTER TABLE firms ADD COLUMN revenue_recognition TEXT NOT NULL DEFAULT 'caixa'
            CHECK (revenue_recognition IN ('caixa', 'competencia'))",
        "ALTER TABLE firms ADD CONSTRAINT firms_finance_tax_form_check CHECK
            ((tax_regime = 'carne_leao') = (legal_form = 'autonomo_pf'))",
        "ALTER TABLE firms ADD CONSTRAINT firms_finance_autonomous_cash_check
            CHECK (legal_form <> 'autonomo_pf' OR revenue_recognition = 'caixa')",
        "CREATE FUNCTION firms_finance_defaults() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP = 'INSERT' OR (NEW.tax_regime IS DISTINCT FROM OLD.tax_regime
                    AND NEW.revenue_recognition IS NOT DISTINCT FROM OLD.revenue_recognition) THEN
                    IF NEW.tax_regime IN ('simples_nacional', 'lucro_presumido', 'carne_leao') THEN
                        NEW.revenue_recognition := 'caixa';
                    ELSE
                        NEW.revenue_recognition := 'competencia';
                    END IF;
                END IF;
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER firms_finance_defaults BEFORE INSERT OR UPDATE OF legal_form, tax_regime
            ON firms FOR EACH ROW EXECUTE FUNCTION firms_finance_defaults()",
        "CREATE TABLE finance_accounts (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            kind TEXT NOT NULL CHECK (kind IN ('banco', 'caixa', 'transitoria_terceiros')),
            name VARCHAR(100) NOT NULL CHECK (length(btrim(name)) > 0),
            bank_code VARCHAR(12), branch VARCHAR(30), account_number_encrypted TEXT,
            account_number_last4 VARCHAR(4), active BOOLEAN NOT NULL DEFAULT TRUE,
            opening_balance_cents BIGINT NOT NULL DEFAULT 0,
            opened_on DATE NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            CHECK ((account_number_encrypted IS NULL) = (account_number_last4 IS NULL)),
            CHECK (account_number_last4 IS NULL OR account_number_last4 ~ '^[0-9]{4}$')
        )",
        "CREATE INDEX finance_accounts_firm_active ON finance_accounts (firm_id, active, name)",
        "CREATE TABLE finance_categories (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            code TEXT NOT NULL,
            name VARCHAR(100) NOT NULL CHECK (length(btrim(name)) > 0),
            nature TEXT NOT NULL CHECK (nature IN ('receita', 'despesa', 'passivo_terceiros', 'retirada_socio', 'transferencia', 'despesa_pessoal')),
            active BOOLEAN NOT NULL DEFAULT TRUE,
            UNIQUE (firm_id, id), UNIQUE (firm_id, code)
        )",
        "CREATE INDEX finance_categories_firm_active ON finance_categories (firm_id, active, name)",
        "CREATE FUNCTION finance_category_nature_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NEW.nature IS DISTINCT FROM OLD.nature AND EXISTS
                    (SELECT 1 FROM finance_entries WHERE firm_id = OLD.firm_id AND category_id = OLD.id) THEN
                    RAISE EXCEPTION 'category nature cannot change after use';
                END IF;
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER finance_categories_nature_guard BEFORE UPDATE OF nature ON finance_categories
            FOR EACH ROW EXECUTE FUNCTION finance_category_nature_guard()",
        "CREATE FUNCTION seed_finance_categories(target_firm BIGINT) RETURNS void LANGUAGE plpgsql AS $$
            BEGIN
                INSERT INTO finance_categories (firm_id, code, name, nature) VALUES
                    (target_firm,'honorarios_contratuais','Honorários contratuais','receita'),
                    (target_firm,'honorarios_exito','Honorários de êxito','receita'),
                    (target_firm,'honorarios_sucumbencia','Honorários de sucumbência','receita'),
                    (target_firm,'reembolso_despesas','Reembolso de despesas','receita'),
                    (target_firm,'aluguel','Aluguel','despesa'),
                    (target_firm,'salarios','Salários','despesa'),
                    (target_firm,'impostos','Impostos','despesa'),
                    (target_firm,'software','Software','despesa'),
                    (target_firm,'custas_adiantadas','Custas adiantadas','despesa'),
                    (target_firm,'valores_terceiros','Valores de terceiros a repassar','passivo_terceiros'),
                    (target_firm,'pro_labore','Pró-labore','retirada_socio'),
                    (target_firm,'distribuicao_lucros','Distribuição de lucros','retirada_socio'),
                    (target_firm,'adiantamento_distribuicao_lucros','Adiantamento de distribuição de lucros','retirada_socio'),
                    (target_firm,'transferencia_contas','Transferência entre contas','transferencia'),
                    (target_firm,'despesa_pessoal','Despesa pessoal','despesa_pessoal')
                ON CONFLICT (firm_id, code) DO NOTHING;
            END;
        $$",
        "CREATE FUNCTION seed_firm_finance_categories() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN PERFORM seed_finance_categories(NEW.id); RETURN NEW; END;
        $$",
        "CREATE TRIGGER firms_seed_finance_categories AFTER INSERT ON firms
            FOR EACH ROW EXECUTE FUNCTION seed_firm_finance_categories()",
        "SELECT seed_finance_categories(id) FROM firms",
        "CREATE TABLE finance_entries (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            account_id BIGINT NOT NULL,
            category_id BIGINT NOT NULL,
            amount_cents BIGINT NOT NULL CHECK (amount_cents BETWEEN 1 AND 1000000000000),
            direction TEXT NOT NULL CHECK (direction IN ('entrada','saida')),
            occurred_on DATE NOT NULL,
            competence_month DATE NOT NULL CHECK (extract(day FROM competence_month) = 1),
            description VARCHAR(140) NOT NULL CHECK (length(btrim(description)) > 0),
            contact_id BIGINT,
            legal_case_id BIGINT,
            created_by BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            reverses_entry_id BIGINT,
            reversal_reason VARCHAR(160),
            transfer_group_id UUID,
            UNIQUE (firm_id, id),
            FOREIGN KEY (firm_id, account_id) REFERENCES finance_accounts(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, category_id) REFERENCES finance_categories(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (contact_id) REFERENCES contacts(id) ON DELETE RESTRICT,
            FOREIGN KEY (legal_case_id) REFERENCES legal_cases(id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, reverses_entry_id) REFERENCES finance_entries(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, created_by) REFERENCES firm_user(firm_id, id) ON DELETE RESTRICT,
            CHECK ((reverses_entry_id IS NULL) = (reversal_reason IS NULL)),
            CHECK (reversal_reason IS NULL OR length(btrim(reversal_reason)) BETWEEN 1 AND 160),
            UNIQUE (firm_id, reverses_entry_id)
        )",
        "CREATE INDEX finance_entries_firm_occurred ON finance_entries (firm_id, occurred_on, id)",
        "CREATE INDEX finance_entries_account_date ON finance_entries (firm_id, account_id, occurred_on)",
        "CREATE INDEX finance_entries_category_date ON finance_entries (firm_id, category_id, occurred_on)",
        "CREATE FUNCTION guard_finance_entry() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE entry_nature TEXT; firm_form TEXT; original finance_entries%ROWTYPE;
            BEGIN
                IF TG_OP <> 'INSERT' THEN RAISE EXCEPTION 'financial entries are append-only; post a reversal'; END IF;
                IF NEW.contact_id IS NOT NULL AND NOT EXISTS (
                    SELECT 1 FROM contacts WHERE firm_id = NEW.firm_id AND id = NEW.contact_id
                ) THEN
                    RAISE EXCEPTION 'finance entry contact must belong to the same firm';
                END IF;
                IF NEW.legal_case_id IS NOT NULL AND NOT EXISTS (
                    SELECT 1 FROM legal_cases WHERE firm_id = NEW.firm_id AND id = NEW.legal_case_id
                ) THEN
                    RAISE EXCEPTION 'finance entry legal case must belong to the same firm';
                END IF;
                SELECT nature INTO entry_nature FROM finance_categories WHERE firm_id = NEW.firm_id AND id = NEW.category_id;
                SELECT legal_form INTO firm_form FROM firms WHERE id = NEW.firm_id;
                IF entry_nature = 'despesa_pessoal' AND firm_form <> 'autonomo_pf' AND NEW.reverses_entry_id IS NULL THEN
                    RAISE EXCEPTION 'Despesa pessoal não pode ser lançada nos livros da sociedade. Registre pró-labore, distribuição de lucros ou adiantamento de distribuição.';
                END IF;
                IF NEW.reverses_entry_id IS NOT NULL THEN
                    SELECT * INTO original FROM finance_entries WHERE firm_id = NEW.firm_id AND id = NEW.reverses_entry_id;
                    IF NOT FOUND OR original.amount_cents <> NEW.amount_cents
                       OR original.direction = NEW.direction OR original.account_id <> NEW.account_id THEN
                        RAISE EXCEPTION 'reversal must match the original amount and account with opposite direction';
                    END IF;
                    IF EXISTS (SELECT 1 FROM finance_entries WHERE firm_id = NEW.firm_id AND reverses_entry_id = original.id) THEN
                        RAISE EXCEPTION 'entry already reversed';
                    END IF;
                END IF;
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER finance_entries_append_only BEFORE INSERT OR UPDATE OR DELETE ON finance_entries
            FOR EACH ROW EXECUTE FUNCTION guard_finance_entry()",
        "CREATE TRIGGER finance_entries_no_truncate BEFORE TRUNCATE ON finance_entries
            FOR EACH STATEMENT EXECUTE FUNCTION guard_finance_entry()",
        "CREATE FUNCTION validate_finance_transfer_group() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE linked_count BIGINT; sum_entries BIGINT; account_count BIGINT; nature_match BOOLEAN;
            BEGIN
                IF NEW.transfer_group_id IS NOT NULL THEN
                    SELECT count(*), sum(amount_cents), count(DISTINCT account_id),
                        bool_and(direction IN ('entrada','saida') AND c.nature = 'transferencia')
                    INTO linked_count, sum_entries, account_count, nature_match
                    FROM finance_entries e JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
                    WHERE e.firm_id = NEW.firm_id AND e.transfer_group_id = NEW.transfer_group_id;
                    IF linked_count <> 2 OR sum_entries <> 2 * NEW.amount_cents OR account_count <> 2 OR NOT nature_match
                       OR (SELECT count(*) FROM finance_entries WHERE firm_id = NEW.firm_id
                            AND transfer_group_id = NEW.transfer_group_id AND direction = 'entrada') <> 1 THEN
                        RAISE EXCEPTION 'transfer group must contain one matching entry per account';
                    END IF;
                END IF;
                RETURN NULL;
            END;
        $$",
        "CREATE CONSTRAINT TRIGGER finance_transfer_group_check AFTER INSERT ON finance_entries
            DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION validate_finance_transfer_group()",
        "CREATE FUNCTION finance_accounts_no_delete() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN RAISE EXCEPTION 'finance accounts must be deactivated, not deleted'; END;
        $$",
        "CREATE TRIGGER finance_accounts_no_delete BEFORE DELETE ON finance_accounts
            FOR EACH ROW EXECUTE FUNCTION finance_accounts_no_delete()",
        "CREATE TRIGGER finance_accounts_no_truncate BEFORE TRUNCATE ON finance_accounts
            FOR EACH STATEMENT EXECUTE FUNCTION finance_accounts_no_delete()",
        "CREATE VIEW finance_account_balances AS
            SELECT a.firm_id, a.id AS account_id,
                a.opening_balance_cents + COALESCE(SUM(CASE e.direction WHEN 'entrada' THEN e.amount_cents ELSE -e.amount_cents END), 0) AS balance_cents
            FROM finance_accounts a LEFT JOIN finance_entries e ON e.firm_id = a.firm_id AND e.account_id = a.id
            GROUP BY a.firm_id, a.id, a.opening_balance_cents",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

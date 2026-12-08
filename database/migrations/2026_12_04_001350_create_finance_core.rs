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
                IF NEW.legal_form = 'autonomo_pf' THEN
                    NEW.revenue_recognition := 'caixa';
                ELSIF current_setting('actaz.finance_recognition_override', true) IS DISTINCT FROM 'on'
                    AND (TG_OP = 'INSERT' OR (NEW.tax_regime IS DISTINCT FROM OLD.tax_regime
                    AND NEW.revenue_recognition IS NOT DISTINCT FROM OLD.revenue_recognition)) THEN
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
        "CREATE FUNCTION finance_category_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NEW.code IS DISTINCT FROM OLD.code AND OLD.code IN (
                    'honorarios_contratuais','honorarios_exito','honorarios_sucumbencia',
                    'reembolso_despesas','aluguel','salarios','impostos','software',
                    'custas_adiantadas','valores_terceiros','pro_labore','distribuicao_lucros',
                    'adiantamento_distribuicao_lucros','transferencia_contas','despesa_pessoal'
                ) THEN
                    RAISE EXCEPTION 'default finance category codes are immutable';
                END IF;
                -- Application mutations lock finance settings before category, account(s), then entries.
                -- A direct SQL UPDATE may already hold this category row before this trigger requests the
                -- firm row; PostgreSQL aborts a deadlock participant, so no conflicting write can commit.
                IF NEW.nature IS DISTINCT FROM OLD.nature THEN
                    PERFORM id FROM firms WHERE id = OLD.firm_id FOR UPDATE;
                    PERFORM id FROM finance_categories WHERE firm_id = OLD.firm_id AND id = OLD.id FOR UPDATE;
                    IF OLD.code = 'transferencia_contas' THEN
                        RAISE EXCEPTION 'reserved transfer category nature is immutable';
                    END IF;
                    IF EXISTS (SELECT 1 FROM finance_entries WHERE firm_id = OLD.firm_id AND category_id = OLD.id) THEN
                        RAISE EXCEPTION 'category nature cannot change after use';
                    END IF;
                END IF;
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER finance_categories_guard BEFORE UPDATE OF code, nature ON finance_categories
            FOR EACH ROW EXECUTE FUNCTION finance_category_guard()",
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
        "ALTER TABLE activity_log ADD COLUMN subject_key TEXT",
        "CREATE TABLE finance_entries (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            account_id BIGINT NOT NULL,
            category_id BIGINT NOT NULL,
            amount_cents BIGINT NOT NULL CHECK (amount_cents > 0),
            direction TEXT NOT NULL CHECK (direction IN ('entrada','saida')),
            occurred_on DATE NOT NULL,
            competence_month DATE NOT NULL CHECK (extract(day FROM competence_month) = 1),
            description TEXT NOT NULL,
            created_by BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            reverses_entry_id BIGINT,
            reversal_reason VARCHAR(160),
            transfer_group_id UUID,
            UNIQUE (firm_id, id),
            FOREIGN KEY (firm_id, account_id) REFERENCES finance_accounts(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, category_id) REFERENCES finance_categories(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, reverses_entry_id) REFERENCES finance_entries(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, created_by) REFERENCES firm_user(firm_id, id) ON DELETE RESTRICT,
            CHECK ((reverses_entry_id IS NULL) = (reversal_reason IS NULL)),
            CHECK (reversal_reason IS NULL OR length(btrim(reversal_reason)) BETWEEN 1 AND 160)
        )",
        "CREATE UNIQUE INDEX finance_entries_transfer_leg_unique
            ON finance_entries (firm_id, transfer_group_id, direction)
            WHERE transfer_group_id IS NOT NULL",
        "CREATE UNIQUE INDEX finance_entries_reversal_original_unique
            ON finance_entries (firm_id, reverses_entry_id)
            WHERE reverses_entry_id IS NOT NULL",
        "CREATE INDEX finance_entries_firm_occurred ON finance_entries (firm_id, occurred_on, id)",
        "CREATE INDEX finance_entries_account_date ON finance_entries (firm_id, account_id, occurred_on)",
        "CREATE INDEX finance_entries_category_date ON finance_entries (firm_id, category_id, occurred_on)",
        "ALTER TABLE legal_cases ADD CONSTRAINT legal_cases_firm_id_id_finance_unique UNIQUE (firm_id, id)",
        "CREATE TABLE finance_entry_links (
            entry_id BIGINT PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            contact_id BIGINT,
            legal_case_id BIGINT,
            FOREIGN KEY (firm_id, entry_id) REFERENCES finance_entries(firm_id, id) ON DELETE CASCADE,
            FOREIGN KEY (firm_id, contact_id) REFERENCES contacts(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, legal_case_id) REFERENCES legal_cases(firm_id, id) ON DELETE RESTRICT,
            CHECK (contact_id IS NOT NULL OR legal_case_id IS NOT NULL)
        )",
        "CREATE INDEX finance_entry_links_contact ON finance_entry_links (firm_id, contact_id) WHERE contact_id IS NOT NULL",
        "CREATE INDEX finance_entry_links_case ON finance_entry_links (firm_id, legal_case_id) WHERE legal_case_id IS NOT NULL",
        "CREATE FUNCTION guard_finance_entry() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE entry_nature TEXT; firm_form TEXT; account_active BOOLEAN; category_active BOOLEAN;
                    original finance_entries%ROWTYPE;
            BEGIN
                IF TG_OP = 'UPDATE' THEN
                    IF current_setting('actaz.finance_description_rotation', true) = 'on'
                       AND NEW.description IS DISTINCT FROM OLD.description
                       AND (to_jsonb(NEW) - 'description') = (to_jsonb(OLD) - 'description') THEN
                        RETURN NEW;
                    END IF;
                    RAISE EXCEPTION 'financial entries are append-only; post a reversal';
                ELSIF TG_OP = 'DELETE' THEN
                    RAISE EXCEPTION 'financial entries are append-only; post a reversal';
                ELSIF TG_OP = 'TRUNCATE' THEN
                    RAISE EXCEPTION 'financial entries are append-only; post a reversal';
                END IF;
                SELECT legal_form INTO firm_form FROM firms WHERE id = NEW.firm_id FOR SHARE;
                SELECT nature, active INTO entry_nature, category_active FROM finance_categories
                    WHERE firm_id = NEW.firm_id AND id = NEW.category_id FOR SHARE;
                SELECT active INTO account_active FROM finance_accounts
                    WHERE firm_id = NEW.firm_id AND id = NEW.account_id FOR SHARE;
                IF firm_form IS NULL OR entry_nature IS NULL OR account_active IS NULL OR category_active IS NULL
                   OR (NEW.reverses_entry_id IS NULL AND
                       (account_active IS DISTINCT FROM TRUE OR category_active IS DISTINCT FROM TRUE)) THEN
                    RAISE EXCEPTION 'finance entry requires same-firm settings, category and an active account';
                END IF;
                IF (entry_nature = 'transferencia') <> (NEW.transfer_group_id IS NOT NULL) THEN
                    RAISE EXCEPTION 'transfer entries require the reserved transfer group';
                END IF;
                IF entry_nature = 'despesa_pessoal' AND firm_form <> 'autonomo_pf' AND NEW.reverses_entry_id IS NULL THEN
                    RAISE EXCEPTION 'Despesa pessoal não pode ser lançada nos livros da sociedade. Registre pró-labore, distribuição de lucros ou adiantamento de distribuição.';
                END IF;
                IF NEW.reverses_entry_id IS NOT NULL THEN
                    SELECT * INTO original FROM finance_entries
                    WHERE firm_id = NEW.firm_id AND id = NEW.reverses_entry_id FOR SHARE;
                    IF NOT FOUND OR original.amount_cents <> NEW.amount_cents
                       OR original.direction = NEW.direction OR original.account_id <> NEW.account_id
                       OR original.category_id <> NEW.category_id THEN
                        RAISE EXCEPTION 'reversal must keep original category, account and amount with opposite direction';
                    END IF;
                    IF entry_nature = 'despesa_pessoal' AND firm_form <> 'autonomo_pf'
                       AND (SELECT c.nature FROM finance_categories c
                            WHERE c.firm_id = original.firm_id AND c.id = original.category_id) <> 'despesa_pessoal' THEN
                        RAISE EXCEPTION 'society personal expense reversal is allowed only for a historical PF expense';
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
            DECLARE linked_count BIGINT; account_count BIGINT; entries_in BIGINT; entries_out BIGINT;
            BEGIN
                IF NEW.transfer_group_id IS NOT NULL THEN
                    SELECT count(*), count(DISTINCT account_id), count(*) FILTER (WHERE direction = 'entrada'),
                        count(*) FILTER (WHERE direction = 'saida')
                    INTO linked_count, account_count, entries_in, entries_out
                    FROM finance_entries WHERE firm_id = NEW.firm_id AND transfer_group_id = NEW.transfer_group_id;
                    IF linked_count <> 2 OR account_count <> 2 OR entries_in <> 1 OR entries_out <> 1
                       OR (SELECT min(amount_cents) <> max(amount_cents) FROM finance_entries
                           WHERE firm_id = NEW.firm_id AND transfer_group_id = NEW.transfer_group_id) THEN
                        RAISE EXCEPTION 'transfer group must contain two equal opposite entries on different accounts';
                    END IF;
                END IF;
                RETURN NULL;
            END;
        $$",
        "CREATE CONSTRAINT TRIGGER finance_transfer_group_check AFTER INSERT ON finance_entries
            DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION validate_finance_transfer_group()",
        "CREATE FUNCTION validate_finance_reversal_group() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE original_group UUID; original_legs BIGINT; reversal_legs BIGINT;
                    linked_reversals BIGINT; distinct_originals BIGINT; distinct_original_groups BIGINT;
            BEGIN
                IF NEW.reverses_entry_id IS NOT NULL THEN
                    SELECT transfer_group_id INTO original_group FROM finance_entries
                    WHERE firm_id = NEW.firm_id AND id = NEW.reverses_entry_id;
                    IF original_group IS NOT NULL AND NEW.transfer_group_id IS NULL THEN
                        RAISE EXCEPTION 'reversed transfer legs must share a reversal group';
                    END IF;
                END IF;
                IF NEW.transfer_group_id IS NULL OR NOT EXISTS (
                    SELECT 1 FROM finance_entries r WHERE r.firm_id = NEW.firm_id
                        AND r.transfer_group_id = NEW.transfer_group_id AND r.reverses_entry_id IS NOT NULL
                ) THEN
                    RETURN NULL;
                END IF;
                SELECT count(*), count(r.reverses_entry_id), count(DISTINCT r.reverses_entry_id),
                    count(DISTINCT o.transfer_group_id), min(o.transfer_group_id::text)::uuid
                INTO reversal_legs, linked_reversals, distinct_originals, distinct_original_groups, original_group
                FROM finance_entries r
                LEFT JOIN finance_entries o ON o.firm_id = r.firm_id AND o.id = r.reverses_entry_id
                WHERE r.firm_id = NEW.firm_id AND r.transfer_group_id = NEW.transfer_group_id;
                IF reversal_legs <> 2 OR linked_reversals <> 2 OR distinct_originals <> 2
                   OR distinct_original_groups <> 1 OR original_group IS NULL THEN
                    RAISE EXCEPTION 'a reversal group must contain exactly both legs of one original transfer';
                END IF;
                SELECT count(*) INTO original_legs FROM finance_entries
                WHERE firm_id = NEW.firm_id AND transfer_group_id = original_group;
                IF original_legs <> 2 THEN
                    RAISE EXCEPTION 'a reversal group must mirror exactly one original transfer';
                END IF;
                RETURN NULL;
            END;
        $$",
        "CREATE CONSTRAINT TRIGGER finance_reversal_check AFTER INSERT ON finance_entries
            DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION validate_finance_reversal_group()",
        "CREATE FUNCTION finance_accounts_no_delete() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN RAISE EXCEPTION 'finance accounts must be deactivated, not deleted'; END;
        $$",
        "CREATE TRIGGER finance_accounts_no_delete BEFORE DELETE ON finance_accounts
            FOR EACH ROW EXECUTE FUNCTION finance_accounts_no_delete()",
        "CREATE TRIGGER finance_accounts_no_truncate BEFORE TRUNCATE ON finance_accounts
            FOR EACH STATEMENT EXECUTE FUNCTION finance_accounts_no_delete()",
        "CREATE VIEW finance_account_balances AS
            SELECT a.firm_id, a.id AS account_id,
                a.opening_balance_cents::numeric + COALESCE(SUM(CASE e.direction WHEN 'entrada' THEN e.amount_cents ELSE -e.amount_cents END), 0) AS balance_cents
            FROM finance_accounts a LEFT JOIN finance_entries e ON e.firm_id = a.firm_id AND e.account_id = a.id
            GROUP BY a.firm_id, a.id, a.opening_balance_cents",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

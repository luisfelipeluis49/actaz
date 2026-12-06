//! Accounts payable and receivable titles and settlements (#47).
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "CREATE TABLE finance_titles (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            kind TEXT NOT NULL CHECK (kind IN ('pagar','receber')),
            category_id BIGINT NOT NULL,
            default_account_id BIGINT,
            description TEXT NOT NULL,
            document_number VARCHAR(40),
            issued_on DATE NOT NULL,
            due_on DATE NOT NULL,
            competence_month DATE NOT NULL CHECK (extract(day FROM competence_month) = 1),
            amount_cents BIGINT NOT NULL CHECK (amount_cents > 0),
            status TEXT NOT NULL DEFAULT 'aberto' CHECK (status IN ('aberto','parcial','quitado','cancelado')),
            installment_group_id UUID,
            installment_index SMALLINT,
            installment_total SMALLINT,
            cancellation_reason VARCHAR(160),
            created_by BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            FOREIGN KEY (firm_id, category_id) REFERENCES finance_categories(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, default_account_id) REFERENCES finance_accounts(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, created_by) REFERENCES firm_user(firm_id, id) ON DELETE RESTRICT,
            CHECK ((installment_group_id IS NULL AND installment_index IS NULL AND installment_total IS NULL) OR
                (installment_group_id IS NOT NULL AND installment_index BETWEEN 1 AND installment_total AND installment_total BETWEEN 2 AND 60)),
            CHECK ((status = 'cancelado') = (cancellation_reason IS NOT NULL)),
            CHECK (cancellation_reason IS NULL OR length(btrim(cancellation_reason)) BETWEEN 1 AND 160),
            CHECK (document_number IS NULL OR length(btrim(document_number)) BETWEEN 1 AND 40)
        )",
        "CREATE INDEX finance_titles_firm_due ON finance_titles (firm_id, kind, due_on, status)",
        "CREATE FUNCTION finance_title_no_truncate() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN RAISE EXCEPTION 'finance title records are retained'; END; $$",
        "CREATE TRIGGER finance_titles_no_truncate BEFORE TRUNCATE ON finance_titles
            FOR EACH STATEMENT EXECUTE FUNCTION finance_title_no_truncate()",
        "CREATE FUNCTION finance_title_category_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NEW.nature IS DISTINCT FROM OLD.nature AND EXISTS (
                    SELECT 1 FROM finance_titles WHERE firm_id=OLD.firm_id AND category_id=OLD.id
                ) THEN RAISE EXCEPTION 'category nature cannot change after use by a finance title'; END IF;
                RETURN NEW;
            END; $$",
        "CREATE TRIGGER finance_title_categories_guard BEFORE UPDATE OF nature ON finance_categories
            FOR EACH ROW EXECUTE FUNCTION finance_title_category_guard()",
        "CREATE TABLE finance_title_links (
            firm_id BIGINT NOT NULL,
            title_id BIGINT NOT NULL,
            contact_id BIGINT,
            legal_case_id BIGINT,
            PRIMARY KEY (firm_id, title_id),
            FOREIGN KEY (firm_id, title_id) REFERENCES finance_titles(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, contact_id) REFERENCES contacts(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, legal_case_id) REFERENCES legal_cases(firm_id, id) ON DELETE RESTRICT,
            CHECK (contact_id IS NOT NULL OR legal_case_id IS NOT NULL)
        )",
        "CREATE INDEX finance_title_links_contact ON finance_title_links (firm_id, contact_id) WHERE contact_id IS NOT NULL",
        "CREATE INDEX finance_title_links_case ON finance_title_links (firm_id, legal_case_id) WHERE legal_case_id IS NOT NULL",
        "CREATE TABLE finance_title_settlements (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL,
            title_id BIGINT NOT NULL,
            entry_id BIGINT NOT NULL,
            principal_cents BIGINT NOT NULL CHECK (principal_cents > 0),
            acrescimo_cents BIGINT NOT NULL DEFAULT 0 CHECK (acrescimo_cents >= 0),
            desconto_cents BIGINT NOT NULL DEFAULT 0 CHECK (desconto_cents >= 0),
            paid_on DATE NOT NULL,
            reversed_by_entry_id BIGINT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            UNIQUE (firm_id, entry_id),
            FOREIGN KEY (firm_id, title_id) REFERENCES finance_titles(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, entry_id) REFERENCES finance_entries(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, reversed_by_entry_id) REFERENCES finance_entries(firm_id, id) ON DELETE RESTRICT,
            CHECK (reversed_by_entry_id IS NULL OR reversed_by_entry_id <> entry_id)
        )",
        "CREATE INDEX finance_title_settlements_active ON finance_title_settlements (firm_id, title_id) WHERE reversed_by_entry_id IS NULL",
        "CREATE TRIGGER finance_title_settlements_no_truncate BEFORE TRUNCATE ON finance_title_settlements
            FOR EACH STATEMENT EXECUTE FUNCTION finance_title_no_truncate()",
        "CREATE FUNCTION guard_finance_title_settlement_reversal() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NEW.reverses_entry_id IS NOT NULL
                   AND current_setting('actaz.finance_title_settlement_undo', true) IS DISTINCT FROM 'on'
                   AND EXISTS (SELECT 1 FROM finance_title_settlements
                       WHERE firm_id = NEW.firm_id AND entry_id = NEW.reverses_entry_id
                         AND reversed_by_entry_id IS NULL) THEN
                    RAISE EXCEPTION 'settlement entries must be reversed through title settlement undo';
                END IF;
                RETURN NEW;
            END; $$",
        "CREATE TRIGGER finance_entries_title_settlement_reversal_guard BEFORE INSERT ON finance_entries
            FOR EACH ROW EXECUTE FUNCTION guard_finance_title_settlement_reversal()",
        "CREATE FUNCTION finance_title_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE nature TEXT; expected_nature TEXT; category_active BOOLEAN; account_active BOOLEAN;
            BEGIN
                IF TG_OP = 'DELETE' THEN RAISE EXCEPTION 'finance titles are retained'; END IF;
                IF TG_OP = 'INSERT' AND NEW.status IS DISTINCT FROM 'aberto' THEN
                    RAISE EXCEPTION 'new finance titles must start open';
                END IF;
                IF TG_OP = 'UPDATE' AND current_setting('actaz.finance_title_description_rotation', true) = 'on'
                   AND NEW.description IS DISTINCT FROM OLD.description
                   AND (to_jsonb(NEW) - 'description') = (to_jsonb(OLD) - 'description') THEN
                    RETURN NEW;
                END IF;
                IF TG_OP = 'UPDATE' AND (NEW.amount_cents, NEW.kind, NEW.firm_id, NEW.category_id)
                   IS DISTINCT FROM (OLD.amount_cents, OLD.kind, OLD.firm_id, OLD.category_id)
                   AND EXISTS (SELECT 1 FROM finance_title_settlements WHERE firm_id = OLD.firm_id AND title_id = OLD.id) THEN
                    RAISE EXCEPTION 'settled title fields are immutable';
                END IF;
                IF TG_OP = 'INSERT' THEN
                    SELECT c.nature,c.active INTO nature,category_active FROM finance_categories c
                        WHERE c.firm_id=NEW.firm_id AND c.id=NEW.category_id;
                    expected_nature := CASE NEW.kind WHEN 'pagar' THEN 'despesa' WHEN 'receber' THEN 'receita' ELSE '' END;
                    IF NOT FOUND OR category_active IS DISTINCT FROM TRUE OR nature <> expected_nature THEN
                        RAISE EXCEPTION 'finance title requires an active compatible category';
                    END IF;
                    IF NEW.default_account_id IS NOT NULL THEN
                        SELECT active INTO account_active FROM finance_accounts WHERE firm_id=NEW.firm_id AND id=NEW.default_account_id;
                        IF account_active IS DISTINCT FROM TRUE THEN RAISE EXCEPTION 'default account must be active'; END IF;
                    END IF;
                END IF;
                IF TG_OP = 'UPDATE' AND (NEW.kind IS DISTINCT FROM OLD.kind OR NEW.category_id IS DISTINCT FROM OLD.category_id) THEN
                    SELECT c.nature,c.active INTO nature,category_active FROM finance_categories c
                        WHERE c.firm_id=NEW.firm_id AND c.id=NEW.category_id;
                    expected_nature := CASE NEW.kind WHEN 'pagar' THEN 'despesa' WHEN 'receber' THEN 'receita' ELSE '' END;
                    IF NOT FOUND OR category_active IS DISTINCT FROM TRUE OR nature <> expected_nature THEN
                        RAISE EXCEPTION 'finance title requires an active compatible category';
                    END IF;
                END IF;
                IF TG_OP = 'UPDATE' AND NEW.status IS DISTINCT FROM OLD.status
                   AND current_setting('actaz.finance_title_status', true) IS DISTINCT FROM 'on'
                   AND NEW.status <> 'cancelado' THEN
                    RAISE EXCEPTION 'title status is derived from settlements';
                END IF;
                IF NEW.status = 'cancelado' AND OLD.status <> 'cancelado'
                   AND EXISTS (SELECT 1 FROM finance_title_settlements WHERE firm_id = OLD.firm_id AND title_id = OLD.id AND reversed_by_entry_id IS NULL) THEN
                    RAISE EXCEPTION 'titles with active settlements cannot be cancelled';
                END IF;
                RETURN NEW;
            END; $$",
        "CREATE TRIGGER finance_title_guard BEFORE INSERT OR UPDATE OR DELETE ON finance_titles FOR EACH ROW EXECUTE FUNCTION finance_title_guard()",
        "CREATE FUNCTION finance_title_settlement_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE title finance_titles%ROWTYPE; active_principal BIGINT; expected_direction TEXT;
                    entry finance_entries%ROWTYPE; reverse finance_entries%ROWTYPE;
            BEGIN
                IF TG_OP = 'DELETE' THEN RAISE EXCEPTION 'finance title settlements are append-only'; END IF;
                IF TG_OP = 'INSERT' AND NEW.reversed_by_entry_id IS NOT NULL THEN
                    RAISE EXCEPTION 'new settlements cannot be pre-reversed';
                END IF;
                IF TG_OP = 'UPDATE' THEN
                    IF (NEW.firm_id, NEW.title_id, NEW.entry_id, NEW.principal_cents, NEW.acrescimo_cents,
                        NEW.desconto_cents, NEW.paid_on, NEW.created_at)
                       IS DISTINCT FROM (OLD.firm_id, OLD.title_id, OLD.entry_id, OLD.principal_cents,
                        OLD.acrescimo_cents, OLD.desconto_cents, OLD.paid_on, OLD.created_at)
                       OR OLD.reversed_by_entry_id IS NOT NULL OR NEW.reversed_by_entry_id IS NULL THEN
                        RAISE EXCEPTION 'settlement reversal is append-only';
                    END IF;
                    SELECT * INTO reverse FROM finance_entries WHERE firm_id = OLD.firm_id AND id = NEW.reversed_by_entry_id;
                    IF NOT FOUND OR reverse.reverses_entry_id IS DISTINCT FROM OLD.entry_id THEN
                        RAISE EXCEPTION 'settlement must reference its ledger reversal';
                    END IF;
                    RETURN NEW;
                END IF;
                SELECT * INTO title FROM finance_titles WHERE firm_id = NEW.firm_id AND id = NEW.title_id FOR UPDATE;
                IF NOT FOUND OR title.status = 'cancelado' THEN RAISE EXCEPTION 'title is unavailable'; END IF;
                SELECT COALESCE(sum(principal_cents), 0) INTO active_principal FROM finance_title_settlements
                    WHERE firm_id = NEW.firm_id AND title_id = NEW.title_id AND reversed_by_entry_id IS NULL;
                IF active_principal + NEW.principal_cents > title.amount_cents THEN
                    RAISE EXCEPTION 'settlement principal exceeds title balance';
                END IF;
                SELECT * INTO entry FROM finance_entries WHERE firm_id = NEW.firm_id AND id = NEW.entry_id;
                expected_direction := CASE title.kind WHEN 'pagar' THEN 'saida' ELSE 'entrada' END;
                IF NOT FOUND OR entry.direction <> expected_direction
                    OR entry.category_id <> title.category_id
                    OR entry.amount_cents <> NEW.principal_cents + NEW.acrescimo_cents - NEW.desconto_cents
                    OR entry.occurred_on <> NEW.paid_on OR entry.competence_month <> title.competence_month THEN
                    RAISE EXCEPTION 'settlement ledger entry does not match title';
                END IF;
                RETURN NEW;
            END; $$",
        "CREATE TRIGGER finance_title_settlement_guard BEFORE INSERT OR UPDATE OR DELETE ON finance_title_settlements
            FOR EACH ROW EXECUTE FUNCTION finance_title_settlement_guard()",
        "CREATE FUNCTION finance_title_settlement_status() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE target_firm BIGINT; target_title BIGINT; paid BIGINT; original BIGINT; current_status TEXT;
            BEGIN
                target_firm := NEW.firm_id; target_title := NEW.title_id;
                SELECT amount_cents, status INTO original, current_status FROM finance_titles
                    WHERE firm_id = target_firm AND id = target_title FOR UPDATE;
                IF current_status <> 'cancelado' THEN
                    SELECT COALESCE(sum(principal_cents), 0) INTO paid FROM finance_title_settlements
                        WHERE firm_id = target_firm AND title_id = target_title AND reversed_by_entry_id IS NULL;
                    PERFORM set_config('actaz.finance_title_status', 'on', true);
                    UPDATE finance_titles SET status = CASE WHEN paid = 0 THEN 'aberto'
                        WHEN paid >= original THEN 'quitado' ELSE 'parcial' END
                        WHERE firm_id = target_firm AND id = target_title;
                    PERFORM set_config('actaz.finance_title_status', 'off', true);
                END IF;
                RETURN NULL;
            END; $$",
        "CREATE TRIGGER finance_title_settlement_status AFTER INSERT OR UPDATE ON finance_title_settlements
            FOR EACH ROW EXECUTE FUNCTION finance_title_settlement_status()",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

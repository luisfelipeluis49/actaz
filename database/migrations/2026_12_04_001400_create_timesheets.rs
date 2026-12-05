use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for statement in [
        "CREATE TABLE rate_bands (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            code VARCHAR(48) NOT NULL,
            name VARCHAR(100) NOT NULL,
            UNIQUE (firm_id, id), UNIQUE (firm_id, code)
        )",
        "CREATE FUNCTION seed_rate_bands(target_firm BIGINT) RETURNS void LANGUAGE plpgsql AS $$
            BEGIN
                INSERT INTO rate_bands (firm_id, code, name) VALUES
                    (target_firm, 'socio', 'Sócio'),
                    (target_firm, 'associado_senior', 'Associado sênior'),
                    (target_firm, 'associado_pleno', 'Associado pleno'),
                    (target_firm, 'associado_junior', 'Associado júnior'),
                    (target_firm, 'estagiario', 'Estagiário'),
                    (target_firm, 'paralegal', 'Paralegal')
                ON CONFLICT (firm_id, code) DO NOTHING;
            END;
        $$",
        "CREATE FUNCTION firms_seed_rate_bands() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN PERFORM seed_rate_bands(NEW.id); RETURN NEW; END;
        $$",
        "CREATE TRIGGER firms_seed_rate_bands AFTER INSERT ON firms
            FOR EACH ROW EXECUTE FUNCTION firms_seed_rate_bands()",
        "SELECT seed_rate_bands(id) FROM firms",
        "ALTER TABLE firm_user ADD COLUMN rate_band_id BIGINT",
        "ALTER TABLE firm_user ADD COLUMN default_hourly_rate_cents BIGINT CHECK (default_hourly_rate_cents IS NULL OR default_hourly_rate_cents BETWEEN 0 AND 1000000000000)",
        "UPDATE firm_user SET rate_band_id = (SELECT id FROM rate_bands WHERE firm_id = firm_user.firm_id AND code = 'associado_pleno')",
        "ALTER TABLE firm_user ALTER COLUMN rate_band_id SET NOT NULL",
        "ALTER TABLE firm_user ADD CONSTRAINT firm_user_firm_id_id_unique UNIQUE (firm_id, id)",
        "ALTER TABLE firm_user ADD CONSTRAINT firm_user_rate_band_same_firm FOREIGN KEY (firm_id, rate_band_id) REFERENCES rate_bands(firm_id, id) ON DELETE RESTRICT",
        "ALTER TABLE legal_cases ADD CONSTRAINT legal_cases_firm_id_id_unique UNIQUE (firm_id, id)",
        "CREATE FUNCTION firm_user_default_rate_band() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NEW.rate_band_id IS NULL THEN
                    SELECT id INTO NEW.rate_band_id FROM rate_bands WHERE firm_id = NEW.firm_id AND code = 'associado_pleno';
                END IF;
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER firm_user_default_rate_band BEFORE INSERT OR UPDATE OF firm_id, rate_band_id ON firm_user
            FOR EACH ROW EXECUTE FUNCTION firm_user_default_rate_band()",
        "CREATE TABLE case_billing_configs (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            legal_case_id BIGINT NOT NULL,
            billing_mode TEXT NOT NULL DEFAULT 'por_hora' CHECK (billing_mode IN ('por_hora','fixo','mensal','blended')),
            blended_rate_cents BIGINT CHECK (blended_rate_cents IS NULL OR blended_rate_cents BETWEEN 0 AND 1000000000000),
            mask_rates BOOLEAN NOT NULL DEFAULT FALSE,
            UNIQUE (firm_id, legal_case_id),
            FOREIGN KEY (firm_id, legal_case_id) REFERENCES legal_cases(firm_id, id) ON DELETE CASCADE,
            CHECK ((billing_mode = 'blended') = (blended_rate_cents IS NOT NULL))
        )",
        "CREATE TABLE case_rate_overrides (
            firm_id BIGINT NOT NULL,
            legal_case_id BIGINT NOT NULL,
            rate_band_id BIGINT NOT NULL,
            rate_cents BIGINT NOT NULL CHECK (rate_cents BETWEEN 0 AND 1000000000000),
            PRIMARY KEY (firm_id, legal_case_id, rate_band_id),
            FOREIGN KEY (firm_id, legal_case_id) REFERENCES legal_cases(firm_id, id) ON DELETE CASCADE,
            FOREIGN KEY (firm_id, rate_band_id) REFERENCES rate_bands(firm_id, id) ON DELETE CASCADE
        )",
        "CREATE TABLE time_entries (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            membership_id BIGINT NOT NULL,
            legal_case_id BIGINT NOT NULL,
            worked_on DATE NOT NULL,
            minutes INTEGER NOT NULL CHECK (minutes BETWEEN 1 AND 1440),
            description TEXT NOT NULL,
            billable BOOLEAN NOT NULL DEFAULT TRUE,
            status TEXT NOT NULL DEFAULT 'rascunho' CHECK (status IN ('rascunho','enviado','aprovado','faturado')),
            rate_cents_snapshot BIGINT CHECK (rate_cents_snapshot IS NULL OR rate_cents_snapshot BETWEEN 0 AND 1000000000000),
            band_code_snapshot TEXT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            FOREIGN KEY (firm_id, membership_id) REFERENCES firm_user(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, legal_case_id) REFERENCES legal_cases(firm_id, id) ON DELETE RESTRICT,
            CHECK (
                (status IN ('aprovado','faturado') AND rate_cents_snapshot IS NOT NULL AND band_code_snapshot IS NOT NULL)
                OR (status NOT IN ('aprovado','faturado') AND rate_cents_snapshot IS NULL AND band_code_snapshot IS NULL)
            )
        )",
        "CREATE INDEX time_entries_member_week ON time_entries (firm_id, membership_id, worked_on, id)",
        "CREATE INDEX time_entries_case_report ON time_entries (firm_id, legal_case_id, worked_on, status)",
        "CREATE FUNCTION guard_time_entry_day_total() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE day_total INTEGER; old_key BIGINT; new_key BIGINT;
            BEGIN
                new_key := hashtextextended(NEW.firm_id::text || ':' || NEW.membership_id::text || ':' || NEW.worked_on::text, 0);
                IF TG_OP = 'UPDATE' THEN
                    old_key := hashtextextended(OLD.firm_id::text || ':' || OLD.membership_id::text || ':' || OLD.worked_on::text, 0);
                    IF old_key < new_key THEN
                        PERFORM pg_advisory_xact_lock(old_key);
                        PERFORM pg_advisory_xact_lock(new_key);
                    ELSE
                        PERFORM pg_advisory_xact_lock(new_key);
                        PERFORM pg_advisory_xact_lock(old_key);
                    END IF;
                ELSE
                    PERFORM pg_advisory_xact_lock(new_key);
                END IF;
                SELECT COALESCE(SUM(minutes), 0) INTO day_total FROM time_entries
                    WHERE firm_id = NEW.firm_id AND membership_id = NEW.membership_id AND worked_on = NEW.worked_on
                    AND id IS DISTINCT FROM NEW.id;
                IF day_total + NEW.minutes > 1440 THEN
                    RAISE EXCEPTION 'member daily time limit exceeded' USING ERRCODE = '23514';
                END IF;
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER time_entries_day_total BEFORE INSERT OR UPDATE OF minutes, worked_on, membership_id
            ON time_entries FOR EACH ROW EXECUTE FUNCTION guard_time_entry_day_total()",
        "CREATE FUNCTION guard_billed_time_entry() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF OLD.status = 'faturado' THEN
                    IF TG_OP = 'DELETE' OR current_setting('actaz.timesheets_key_rotation', true) IS DISTINCT FROM 'on'
                       OR ROW(NEW.id, NEW.firm_id, NEW.membership_id, NEW.legal_case_id, NEW.worked_on, NEW.minutes,
                              NEW.billable, NEW.status, NEW.rate_cents_snapshot, NEW.band_code_snapshot,
                              NEW.created_at, NEW.updated_at)
                          IS DISTINCT FROM
                          ROW(OLD.id, OLD.firm_id, OLD.membership_id, OLD.legal_case_id, OLD.worked_on, OLD.minutes,
                              OLD.billable, OLD.status, OLD.rate_cents_snapshot, OLD.band_code_snapshot,
                              OLD.created_at, OLD.updated_at)
                    THEN
                        RAISE EXCEPTION 'billed time entries are immutable';
                    END IF;
                END IF;
                IF TG_OP = 'DELETE' AND OLD.status NOT IN ('rascunho','enviado') THEN
                    RAISE EXCEPTION 'only draft or submitted time entries may be deleted';
                END IF;
                IF TG_OP = 'DELETE' THEN RETURN OLD; END IF;
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER time_entries_billed_immutable BEFORE UPDATE OR DELETE ON time_entries
            FOR EACH ROW EXECUTE FUNCTION guard_billed_time_entry()",
        "CREATE FUNCTION guard_time_entry_transition() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP = 'UPDATE' AND OLD.status <> NEW.status AND NOT (
                    (OLD.status = 'rascunho' AND NEW.status = 'enviado') OR
                    (OLD.status = 'enviado' AND NEW.status = 'aprovado') OR
                    (OLD.status = 'aprovado' AND NEW.status = 'enviado') OR
                    (OLD.status = 'aprovado' AND NEW.status = 'faturado')
                ) THEN RAISE EXCEPTION 'invalid time entry status transition'; END IF;
                IF TG_OP = 'UPDATE' AND OLD.status IN ('aprovado','faturado') AND
                    NOT (current_setting('actaz.timesheets_key_rotation', true) IS NOT DISTINCT FROM 'on' AND
                        ROW(NEW.id, NEW.firm_id, NEW.membership_id, NEW.legal_case_id, NEW.worked_on, NEW.minutes,
                            NEW.billable, NEW.status, NEW.rate_cents_snapshot, NEW.band_code_snapshot,
                            NEW.created_at, NEW.updated_at)
                        IS NOT DISTINCT FROM
                        ROW(OLD.id, OLD.firm_id, OLD.membership_id, OLD.legal_case_id, OLD.worked_on, OLD.minutes,
                            OLD.billable, OLD.status, OLD.rate_cents_snapshot, OLD.band_code_snapshot,
                            OLD.created_at, OLD.updated_at)) AND
                    (NEW.minutes IS DISTINCT FROM OLD.minutes OR NEW.worked_on IS DISTINCT FROM OLD.worked_on
                     OR NEW.description IS DISTINCT FROM OLD.description OR NEW.billable IS DISTINCT FROM OLD.billable
                     OR NEW.legal_case_id IS DISTINCT FROM OLD.legal_case_id OR NEW.membership_id IS DISTINCT FROM OLD.membership_id)
                THEN RAISE EXCEPTION 'approved time entries are immutable'; END IF;
                IF TG_OP = 'UPDATE' AND OLD.status = 'aprovado' AND
                    (NEW.rate_cents_snapshot IS DISTINCT FROM OLD.rate_cents_snapshot OR NEW.band_code_snapshot IS DISTINCT FROM OLD.band_code_snapshot)
                    AND NOT (NEW.status = 'enviado' AND NEW.rate_cents_snapshot IS NULL AND NEW.band_code_snapshot IS NULL)
                THEN RAISE EXCEPTION 'approved rate snapshots are immutable'; END IF;
                RETURN NEW;
            END;
        $$",
        // TODO(#45): invoice billing alone may move approved entries to faturado.
        "CREATE TRIGGER time_entries_transition BEFORE UPDATE ON time_entries
            FOR EACH ROW EXECUTE FUNCTION guard_time_entry_transition()",
    ] {
        tx.query(statement).statement().await?;
    }
    Ok(())
}

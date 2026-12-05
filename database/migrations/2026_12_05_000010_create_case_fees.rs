//! Case-linked fee agreements, recognition events, ownership agreements, and destaque requests (#42).
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE firm_user ADD COLUMN vinculo TEXT NOT NULL DEFAULT 'empregado'
            CHECK (vinculo IN ('socio','associado','empregado','autonomo'))",
        "ALTER TABLE finance_categories ADD CONSTRAINT finance_categories_case_fee_code_check
            CHECK (code NOT IN ('sucumbencia_pendente_rateio','sucumbencia_devida_advogado')
                OR nature = 'passivo_terceiros')",
        "INSERT INTO finance_categories (firm_id,code,name,nature)
            SELECT id,'sucumbencia_pendente_rateio','Sucumbência pendente de rateio','passivo_terceiros' FROM firms
            ON CONFLICT (firm_id,code) DO NOTHING",
        "INSERT INTO finance_categories (firm_id,code,name,nature)
            SELECT id,'sucumbencia_devida_advogado','Sucumbência devida ao advogado','passivo_terceiros' FROM firms
            ON CONFLICT (firm_id,code) DO NOTHING",
        "CREATE FUNCTION seed_case_fee_categories() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                INSERT INTO finance_categories(firm_id,code,name,nature) VALUES
                    (NEW.id,'sucumbencia_pendente_rateio','Sucumbência pendente de rateio','passivo_terceiros'),
                    (NEW.id,'sucumbencia_devida_advogado','Sucumbência devida ao advogado','passivo_terceiros')
                ON CONFLICT (firm_id,code) DO NOTHING;
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER firms_seed_case_fee_categories AFTER INSERT ON firms
            FOR EACH ROW EXECUTE FUNCTION seed_case_fee_categories()",
        "CREATE TABLE case_fee_agreements (
            id BIGSERIAL PRIMARY KEY, firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            legal_case_id BIGINT NOT NULL, client_contact_id BIGINT, version INTEGER NOT NULL CHECK(version > 0),
            supersedes_id BIGINT, fee_kind TEXT NOT NULL CHECK(fee_kind IN ('contratual_fixo','contratual_mensal','exito','hora')),
            amount_cents BIGINT CHECK(amount_cents > 0), success_bps INTEGER CHECK(success_bps BETWEEN 1 AND 10000),
            minimum_cents BIGINT CHECK(minimum_cents > 0), hourly_config_id BIGINT,
            contract_reference_encrypted TEXT, contract_reference_date DATE, contract_filed_on DATE,
            retention_clause_encrypted TEXT, effective_on DATE NOT NULL,
            created_by BIGINT NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE(firm_id,id), UNIQUE(firm_id,legal_case_id,version), UNIQUE(firm_id,supersedes_id),
            FOREIGN KEY(firm_id,legal_case_id) REFERENCES legal_cases(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,client_contact_id) REFERENCES contacts(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,supersedes_id) REFERENCES case_fee_agreements(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,created_by) REFERENCES firm_user(firm_id,id) ON DELETE RESTRICT,
            CHECK ((fee_kind='exito' AND success_bps IS NOT NULL AND amount_cents IS NULL)
                OR (fee_kind IN ('contratual_fixo','contratual_mensal') AND amount_cents IS NOT NULL AND success_bps IS NULL)
                OR (fee_kind='hora' AND amount_cents IS NULL AND success_bps IS NULL)),
            CHECK ((version=1 AND supersedes_id IS NULL) OR (version>1 AND supersedes_id IS NOT NULL)),
            CHECK ((contract_reference_encrypted IS NULL) = (contract_reference_date IS NULL))
        )",
        "CREATE INDEX case_fee_agreements_case ON case_fee_agreements(firm_id,legal_case_id,version DESC,id DESC)",
        "CREATE TABLE case_fee_events (
            id BIGSERIAL PRIMARY KEY, firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            legal_case_id BIGINT NOT NULL, agreement_id BIGINT, event_kind TEXT NOT NULL CHECK(event_kind IN ('contratual','exito','sucumbencia')),
            amount_cents BIGINT NOT NULL CHECK(amount_cents > 0), stage TEXT NOT NULL DEFAULT 'previsao_condicional'
                CHECK(stage IN ('previsao_condicional','a_receber','receita_realizada','cancelado')),
            recognition_on DATE NOT NULL, client_contact_id BIGINT, opposing_contact_id BIGINT,
            responsible_membership_id BIGINT, receivable_title_id BIGINT, settlement_id BIGINT,
            evidence_reference_encrypted TEXT, cancel_reason_encrypted TEXT,
            created_by BIGINT NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now(), updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE(firm_id,id), UNIQUE(firm_id,receivable_title_id), UNIQUE(firm_id,settlement_id),
            FOREIGN KEY(firm_id,legal_case_id) REFERENCES legal_cases(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,agreement_id) REFERENCES case_fee_agreements(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,client_contact_id) REFERENCES contacts(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,opposing_contact_id) REFERENCES contacts(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,responsible_membership_id) REFERENCES firm_user(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,receivable_title_id) REFERENCES finance_titles(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,settlement_id) REFERENCES finance_title_settlements(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,created_by) REFERENCES firm_user(firm_id,id) ON DELETE RESTRICT,
            CHECK ((stage='previsao_condicional' AND receivable_title_id IS NULL AND settlement_id IS NULL)
                OR (stage='a_receber' AND receivable_title_id IS NOT NULL AND settlement_id IS NULL)
                OR (stage='receita_realizada' AND receivable_title_id IS NOT NULL AND settlement_id IS NOT NULL)
                OR (stage='cancelado' AND settlement_id IS NULL)),
            CHECK ((stage='cancelado') = (cancel_reason_encrypted IS NOT NULL))
        )",
        "CREATE INDEX case_fee_events_case ON case_fee_events(firm_id,legal_case_id,recognition_on,id)",
        "CREATE TABLE case_fee_event_titles (
            id BIGSERIAL PRIMARY KEY, firm_id BIGINT NOT NULL, event_id BIGINT NOT NULL,
            finance_title_id BIGINT NOT NULL, owner_kind TEXT NOT NULL CHECK(owner_kind IN ('firm','lawyer','holding')),
            member_id BIGINT, category_code TEXT NOT NULL,
            amount_cents BIGINT NOT NULL CHECK(amount_cents > 0), supersedes_id BIGINT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(), UNIQUE(firm_id,id), UNIQUE(firm_id,finance_title_id),
            FOREIGN KEY(firm_id,event_id) REFERENCES case_fee_events(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,finance_title_id) REFERENCES finance_titles(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,member_id) REFERENCES firm_user(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,supersedes_id) REFERENCES case_fee_event_titles(firm_id,id) ON DELETE RESTRICT,
            CHECK ((owner_kind='firm' AND member_id IS NULL AND category_code IN ('honorarios_sucumbencia','honorarios_contratuais','honorarios_exito'))
                OR (owner_kind='lawyer' AND member_id IS NOT NULL AND category_code='sucumbencia_devida_advogado')
                OR (owner_kind='holding' AND category_code='sucumbencia_pendente_rateio'))
        )",
        "CREATE INDEX case_fee_event_titles_event ON case_fee_event_titles(firm_id,event_id,id)",
        "CREATE FUNCTION case_fee_event_title_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN RAISE EXCEPTION 'case fee event titles are append only'; END; $$",
        "CREATE TRIGGER case_fee_event_title_immutable BEFORE UPDATE OR DELETE ON case_fee_event_titles
            FOR EACH ROW EXECUTE FUNCTION case_fee_event_title_immutable()",
        "CREATE TABLE case_fee_event_transitions (
            id BIGSERIAL PRIMARY KEY, firm_id BIGINT NOT NULL, event_id BIGINT NOT NULL,
            from_stage TEXT, to_stage TEXT NOT NULL, transitioned_on DATE NOT NULL,
            evidence_reference_encrypted TEXT, actor_membership_id BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(), UNIQUE(firm_id,id),
            FOREIGN KEY(firm_id,event_id) REFERENCES case_fee_events(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,actor_membership_id) REFERENCES firm_user(firm_id,id) ON DELETE RESTRICT
        )",
        "CREATE TABLE case_fee_distributions (
            id BIGSERIAL PRIMARY KEY, firm_id BIGINT NOT NULL, event_id BIGINT NOT NULL, member_id BIGINT,
            owner_kind TEXT NOT NULL CHECK(owner_kind IN ('firm','lawyer','holding')),
            amount_cents BIGINT NOT NULL CHECK(amount_cents >= 0), category_code TEXT NOT NULL, finance_title_id BIGINT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(), UNIQUE(firm_id,id),
            FOREIGN KEY(firm_id,event_id) REFERENCES case_fee_events(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,member_id) REFERENCES firm_user(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,finance_title_id) REFERENCES finance_titles(firm_id,id) ON DELETE RESTRICT,
            UNIQUE(firm_id,finance_title_id),
            CHECK ((owner_kind='firm' AND category_code='honorarios_sucumbencia' AND member_id IS NULL)
                OR (owner_kind='lawyer' AND member_id IS NOT NULL AND category_code='sucumbencia_devida_advogado')
                OR (owner_kind='holding' AND category_code='sucumbencia_pendente_rateio')),
            CHECK (finance_title_id IS NULL OR (owner_kind='lawyer' AND category_code='sucumbencia_devida_advogado'))
        )",
        "CREATE FUNCTION case_fee_distribution_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN RAISE EXCEPTION 'case fee distributions are append only'; END; $$",
        "CREATE TRIGGER case_fee_distribution_immutable BEFORE UPDATE OR DELETE ON case_fee_distributions
            FOR EACH ROW EXECUTE FUNCTION case_fee_distribution_immutable()",
        "CREATE TABLE sucumbencia_split_agreements (
            id BIGSERIAL PRIMARY KEY, firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            member_id BIGINT NOT NULL, firm_bps INTEGER NOT NULL CHECK(firm_bps BETWEEN 0 AND 10000),
            lawyer_bps INTEGER NOT NULL CHECK(lawyer_bps BETWEEN 0 AND 10000),
            signed_reference_encrypted TEXT NOT NULL, valid_from DATE NOT NULL, valid_until DATE,
            created_by BIGINT NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now(), UNIQUE(firm_id,id),
            FOREIGN KEY(firm_id,member_id) REFERENCES firm_user(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,created_by) REFERENCES firm_user(firm_id,id) ON DELETE RESTRICT,
            CHECK(firm_bps BETWEEN 1 AND 9999), CHECK(lawyer_bps BETWEEN 1 AND 9999),
            CHECK(firm_bps + lawyer_bps = 10000), CHECK(valid_until IS NULL OR valid_until >= valid_from)
        )",
        "CREATE INDEX sucumbencia_split_active ON sucumbencia_split_agreements(firm_id,member_id,valid_from DESC,id DESC)",
        "CREATE TABLE case_fee_reciprocal_obligations (
            id BIGSERIAL PRIMARY KEY, firm_id BIGINT NOT NULL, event_id BIGINT NOT NULL,
            client_contact_id BIGINT NOT NULL, amount_cents BIGINT NOT NULL CHECK(amount_cents > 0),
            recorded_on DATE NOT NULL, evidence_reference_encrypted TEXT,
            created_by BIGINT NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now(), UNIQUE(firm_id,id),
            UNIQUE(firm_id,event_id),
            FOREIGN KEY(firm_id,event_id) REFERENCES case_fee_events(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,client_contact_id) REFERENCES contacts(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,created_by) REFERENCES firm_user(firm_id,id) ON DELETE RESTRICT
        )",
        "CREATE TABLE case_fee_destaque_requests (
            id BIGSERIAL PRIMARY KEY, firm_id BIGINT NOT NULL, legal_case_id BIGINT NOT NULL, agreement_id BIGINT NOT NULL,
            event_id BIGINT NOT NULL, lifting_reference_encrypted TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'rascunho' CHECK(status IN ('rascunho','pronto_para_protocolo','protocolado')),
            ended_mandate_confirmed BOOLEAN NOT NULL DEFAULT FALSE,
            created_by BIGINT NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now(), updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE(firm_id,id), UNIQUE(firm_id,event_id), FOREIGN KEY(firm_id,legal_case_id) REFERENCES legal_cases(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,agreement_id) REFERENCES case_fee_agreements(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,event_id) REFERENCES case_fee_events(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,created_by) REFERENCES firm_user(firm_id,id) ON DELETE RESTRICT
        )",
        "CREATE FUNCTION case_fee_agreement_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF current_setting('actaz.case_fee_key_rotation',true)='on'
                   AND (to_jsonb(NEW)-'contract_reference_encrypted'-'retention_clause_encrypted') =
                       (to_jsonb(OLD)-'contract_reference_encrypted'-'retention_clause_encrypted') THEN RETURN NEW; END IF;
                RAISE EXCEPTION 'case fee agreements are append only';
            END;
        $$",
        "CREATE TRIGGER case_fee_agreement_immutable BEFORE UPDATE OR DELETE ON case_fee_agreements
            FOR EACH ROW EXECUTE FUNCTION case_fee_agreement_immutable()",
        "CREATE FUNCTION case_fee_split_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF current_setting('actaz.case_fee_key_rotation',true)='on'
                   AND (to_jsonb(NEW)-'signed_reference_encrypted') = (to_jsonb(OLD)-'signed_reference_encrypted') THEN RETURN NEW; END IF;
                RAISE EXCEPTION 'sucumbencia split agreements are append only';
            END;
        $$",
        "CREATE TRIGGER case_fee_split_immutable BEFORE UPDATE OR DELETE ON sucumbencia_split_agreements
            FOR EACH ROW EXECUTE FUNCTION case_fee_split_immutable()",
        "CREATE FUNCTION case_fee_event_transition_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP='DELETE' THEN RAISE EXCEPTION 'case fee events are retained'; END IF;
                IF current_setting('actaz.case_fee_key_rotation',true)='on'
                   AND (to_jsonb(NEW)-'evidence_reference_encrypted'-'cancel_reason_encrypted') =
                       (to_jsonb(OLD)-'evidence_reference_encrypted'-'cancel_reason_encrypted') THEN RETURN NEW; END IF;
                IF NEW.stage IS DISTINCT FROM OLD.stage AND NOT (
                    (OLD.stage='previsao_condicional' AND NEW.stage IN ('a_receber','cancelado')) OR
                    (OLD.stage='a_receber' AND NEW.stage='cancelado') OR
                    (OLD.stage='a_receber' AND NEW.stage='receita_realizada' AND current_setting('actaz.case_fee_lifecycle_sync',true)='on') OR
                    (OLD.stage='receita_realizada' AND NEW.stage='a_receber' AND current_setting('actaz.case_fee_lifecycle_sync',true)='on')
                ) THEN RAISE EXCEPTION 'invalid case fee event transition'; END IF;
                IF NEW.event_kind IS DISTINCT FROM OLD.event_kind OR NEW.amount_cents IS DISTINCT FROM OLD.amount_cents
                   OR NEW.legal_case_id IS DISTINCT FROM OLD.legal_case_id OR NEW.firm_id IS DISTINCT FROM OLD.firm_id THEN
                    RAISE EXCEPTION 'case fee event facts are immutable';
                END IF;
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER case_fee_event_transition_guard BEFORE UPDATE OR DELETE ON case_fee_events
            FOR EACH ROW EXECUTE FUNCTION case_fee_event_transition_guard()",
        "CREATE FUNCTION case_fee_transition_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP='DELETE' THEN RAISE EXCEPTION 'case fee event transitions are append only'; END IF;
                IF current_setting('actaz.case_fee_key_rotation',true)='on'
                   AND (to_jsonb(NEW)-'evidence_reference_encrypted')=(to_jsonb(OLD)-'evidence_reference_encrypted') THEN RETURN NEW; END IF;
                RAISE EXCEPTION 'case fee event transitions are append only';
            END;
        $$",
        "CREATE TRIGGER case_fee_transition_immutable BEFORE UPDATE OR DELETE ON case_fee_event_transitions
            FOR EACH ROW EXECUTE FUNCTION case_fee_transition_immutable()",
        "CREATE FUNCTION case_fee_reciprocal_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP='DELETE' THEN RAISE EXCEPTION 'reciprocal fee obligations are retained'; END IF;
                IF current_setting('actaz.case_fee_key_rotation',true)='on'
                   AND (to_jsonb(NEW)-'evidence_reference_encrypted')=(to_jsonb(OLD)-'evidence_reference_encrypted') THEN RETURN NEW; END IF;
                RAISE EXCEPTION 'reciprocal fee obligations are immutable';
            END;
        $$",
        "CREATE TRIGGER case_fee_reciprocal_immutable BEFORE UPDATE OR DELETE ON case_fee_reciprocal_obligations
            FOR EACH ROW EXECUTE FUNCTION case_fee_reciprocal_immutable()",
        "CREATE FUNCTION case_fee_destaque_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP='DELETE' THEN RAISE EXCEPTION 'destaque requests are retained'; END IF;
                IF current_setting('actaz.case_fee_key_rotation',true)='on'
                   AND (to_jsonb(NEW)-'lifting_reference_encrypted')=(to_jsonb(OLD)-'lifting_reference_encrypted') THEN RETURN NEW; END IF;
                IF NEW.firm_id IS DISTINCT FROM OLD.firm_id OR NEW.legal_case_id IS DISTINCT FROM OLD.legal_case_id
                   OR NEW.agreement_id IS DISTINCT FROM OLD.agreement_id THEN RAISE EXCEPTION 'destaque request identity is immutable'; END IF;
                IF NEW.status IS DISTINCT FROM OLD.status AND NOT ((OLD.status='rascunho' AND NEW.status='pronto_para_protocolo')
                    OR (OLD.status='pronto_para_protocolo' AND NEW.status='protocolado')) THEN
                    RAISE EXCEPTION 'invalid destaque request transition';
                END IF;
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER case_fee_destaque_guard BEFORE UPDATE OR DELETE ON case_fee_destaque_requests
            FOR EACH ROW EXECUTE FUNCTION case_fee_destaque_guard()",
        "CREATE OR REPLACE FUNCTION finance_title_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE nature TEXT; category_code TEXT; expected_nature TEXT; category_active BOOLEAN; account_active BOOLEAN;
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
                    SELECT c.nature,c.code,c.active INTO nature,category_code,category_active FROM finance_categories c
                        WHERE c.firm_id=NEW.firm_id AND c.id=NEW.category_id;
                    expected_nature := CASE WHEN category_code IN ('sucumbencia_devida_advogado','sucumbencia_pendente_rateio') THEN 'passivo_terceiros'
                        ELSE CASE NEW.kind WHEN 'pagar' THEN 'despesa' WHEN 'receber' THEN 'receita' ELSE '' END END;
                    IF NOT FOUND OR category_active IS DISTINCT FROM TRUE OR nature <> expected_nature THEN
                        RAISE EXCEPTION 'finance title requires an active compatible category';
                    END IF;
                    IF NEW.default_account_id IS NOT NULL THEN
                        SELECT active INTO account_active FROM finance_accounts WHERE firm_id=NEW.firm_id AND id=NEW.default_account_id;
                        IF account_active IS DISTINCT FROM TRUE THEN RAISE EXCEPTION 'default account must be active'; END IF;
                    END IF;
                END IF;
                IF TG_OP = 'UPDATE' AND (NEW.kind IS DISTINCT FROM OLD.kind OR NEW.category_id IS DISTINCT FROM OLD.category_id) THEN
                    SELECT c.nature,c.code,c.active INTO nature,category_code,category_active FROM finance_categories c
                        WHERE c.firm_id=NEW.firm_id AND c.id=NEW.category_id;
                    expected_nature := CASE WHEN category_code IN ('sucumbencia_devida_advogado','sucumbencia_pendente_rateio') THEN 'passivo_terceiros'
                        ELSE CASE NEW.kind WHEN 'pagar' THEN 'despesa' WHEN 'receber' THEN 'receita' ELSE '' END END;
                    IF NOT FOUND OR category_active IS DISTINCT FROM TRUE OR nature <> expected_nature THEN
                        RAISE EXCEPTION 'finance title requires an active compatible category';
                    END IF;
                END IF;
                IF TG_OP = 'UPDATE' AND NEW.status IS DISTINCT FROM OLD.status
                   AND current_setting('actaz.finance_title_status', true) IS DISTINCT FROM 'on'
                   AND NEW.status <> 'cancelado' THEN
                    RAISE EXCEPTION 'title status is derived from settlements';
                END IF;
                IF NEW.status = 'cancelado' AND OLD.status <> 'cancelado' THEN
                    IF EXISTS (SELECT 1 FROM invoices i WHERE i.firm_id=OLD.firm_id AND i.receivable_title_id=OLD.id AND i.status<>'cancelada')
                       AND COALESCE(current_setting('actaz.invoice_cancel',true),'') <> 'on' THEN
                        RAISE EXCEPTION 'cancele pela fatura';
                    END IF;
                    IF EXISTS (SELECT 1 FROM finance_title_settlements WHERE firm_id = OLD.firm_id AND title_id = OLD.id AND reversed_by_entry_id IS NULL) THEN
                        RAISE EXCEPTION 'titles with active settlements cannot be cancelled';
                    END IF;
                END IF;
                RETURN NEW;
            END; $$",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

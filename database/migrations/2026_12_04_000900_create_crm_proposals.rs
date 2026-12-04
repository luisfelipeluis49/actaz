use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for statement in [
        "ALTER TABLE firms ADD COLUMN proposal_default_uf VARCHAR(2)",
        "ALTER TABLE opportunities ADD CONSTRAINT opportunities_firm_id_id_unique UNIQUE (firm_id, id)",
        "CREATE TABLE proposal_templates (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            name VARCHAR(100) NOT NULL,
            practice_area TEXT,
            defaults TEXT NOT NULL,
            currency CHAR(3) NOT NULL DEFAULT 'BRL' CHECK (currency = 'BRL')
        )",
        "CREATE INDEX proposal_templates_firm ON proposal_templates (firm_id, id)",
        "CREATE TABLE seccional_fee_minimums (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            uf VARCHAR(2) NOT NULL,
            service VARCHAR(120) NOT NULL,
            practice_area TEXT,
            minimum_cents BIGINT NOT NULL CHECK (minimum_cents BETWEEN 1 AND 1000000000000),
            currency CHAR(3) NOT NULL DEFAULT 'BRL' CHECK (currency = 'BRL')
        )",
        "CREATE INDEX seccional_fee_minimums_firm ON seccional_fee_minimums (firm_id, uf, id)",
        "CREATE TABLE proposals (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            opportunity_id BIGINT NOT NULL,
            series_id BIGINT,
            version INTEGER NOT NULL DEFAULT 1 CHECK (version > 0),
            created_by BIGINT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
            status TEXT NOT NULL DEFAULT 'draft',
            currency CHAR(3) NOT NULL DEFAULT 'BRL' CHECK (currency = 'BRL'),
            terms TEXT NOT NULL,
            issuance TEXT,
            sent_on DATE,
            valid_until DATE,
            resolved_on DATE,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, opportunity_id, id),
            FOREIGN KEY (firm_id, opportunity_id) REFERENCES opportunities(firm_id, id) ON DELETE CASCADE,
            FOREIGN KEY (firm_id, opportunity_id, series_id) REFERENCES proposals(firm_id, opportunity_id, id) ON DELETE CASCADE,
            CHECK ((version = 1 AND series_id IS NULL) OR (version > 1 AND series_id IS NOT NULL)),
            CHECK (
                (status = 'draft' AND issuance IS NULL AND sent_on IS NULL AND valid_until IS NULL AND resolved_on IS NULL)
                OR (status IN ('sent', 'accepted', 'rejected', 'expired') AND issuance IS NOT NULL
                    AND sent_on IS NOT NULL AND valid_until IS NOT NULL AND valid_until > sent_on
                    AND CASE status
                        WHEN 'sent' THEN resolved_on IS NULL
                        WHEN 'expired' THEN resolved_on IS NOT NULL AND resolved_on > valid_until
                        ELSE resolved_on IS NOT NULL AND resolved_on BETWEEN sent_on AND valid_until
                    END)
            )
        )",
        "CREATE UNIQUE INDEX proposals_series_version
            ON proposals (firm_id, opportunity_id, COALESCE(series_id, id), version)",
        "CREATE FUNCTION guard_proposal_version() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF OLD.status <> 'draft' AND (
                    OLD.status <> 'sent' OR NEW.status NOT IN ('accepted', 'rejected', 'expired')
                    OR (to_jsonb(OLD) - ARRAY['status', 'resolved_on'])
                        IS DISTINCT FROM (to_jsonb(NEW) - ARRAY['status', 'resolved_on'])
                ) THEN
                    RAISE EXCEPTION 'issued proposal versions are immutable';
                END IF;
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER guard_proposal_version BEFORE UPDATE ON proposals
            FOR EACH ROW EXECUTE FUNCTION guard_proposal_version()",
    ] {
        tx.query(statement).statement().await?;
    }
    Ok(())
}

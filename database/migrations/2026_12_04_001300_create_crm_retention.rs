use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for statement in [
        "ALTER TABLE contacts ADD COLUMN anonymized_at TIMESTAMP",
        "CREATE TABLE crm_conflict_records (
            id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id),
            subject_name TEXT NOT NULL,
            subject_document_index TEXT,
            opposing_parties JSONB NOT NULL,
            opposing_party_names TEXT NOT NULL,
            triage_date DATE NOT NULL,
            erased_on DATE NOT NULL,
            purge_on DATE NOT NULL
        )",
        "CREATE INDEX crm_conflict_records_firm_purge ON crm_conflict_records (firm_id, purge_on, id)",
        "CREATE TABLE crm_funnel_aggregates (
            firm_id BIGINT NOT NULL REFERENCES firms(id),
            period_month DATE NOT NULL,
            practice_area TEXT NOT NULL,
            source_channel TEXT,
            outcome TEXT NOT NULL CHECK (outcome IN ('won', 'lost')),
            loss_reason TEXT,
            assignee_membership_id BIGINT,
            count BIGINT NOT NULL CHECK (count > 0),
            UNIQUE NULLS NOT DISTINCT (firm_id, period_month, practice_area, source_channel, outcome, loss_reason, assignee_membership_id)
        )",
        "CREATE FUNCTION protect_crm_conflict_record() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF TG_OP = 'DELETE' AND current_setting('actaz.crm_erasure', true) = 'on' THEN
                RETURN OLD;
            END IF;
            IF TG_OP = 'UPDATE' AND current_setting('actaz.crm_conflict_rotation', true) = 'on'
               AND (to_jsonb(OLD) - ARRAY['subject_name', 'opposing_party_names'])
                   = (to_jsonb(NEW) - ARRAY['subject_name', 'opposing_party_names']) THEN
                RETURN NEW;
            END IF;
            RAISE EXCEPTION 'CRM conflict records are append-only';
         END $$",
        "CREATE TRIGGER crm_conflict_records_guard BEFORE UPDATE OR DELETE ON crm_conflict_records
         FOR EACH ROW EXECUTE FUNCTION protect_crm_conflict_record()",
        "CREATE TRIGGER crm_conflict_records_no_truncate BEFORE TRUNCATE ON crm_conflict_records
         FOR EACH STATEMENT EXECUTE FUNCTION protect_crm_conflict_record()",
        "CREATE FUNCTION protect_issued_proposal_removal() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF TG_OP = 'DELETE' AND (OLD.status = 'draft' OR current_setting('actaz.crm_erasure', true) = 'on') THEN
                RETURN OLD;
            END IF;
            RAISE EXCEPTION 'Issued proposals may only be removed by CRM erasure';
         END $$",
        "CREATE TRIGGER proposals_no_issued_removal BEFORE DELETE ON proposals
         FOR EACH ROW EXECUTE FUNCTION protect_issued_proposal_removal()",
        "CREATE TRIGGER proposals_no_truncate BEFORE TRUNCATE ON proposals
         FOR EACH STATEMENT EXECUTE FUNCTION protect_issued_proposal_removal()",
        r#"CREATE OR REPLACE FUNCTION reject_contact_consent_mutation() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF TG_OP = 'DELETE' AND current_setting('actaz.crm_erasure', true) = 'on' THEN
                RETURN NULL;
            END IF;
            RAISE EXCEPTION 'Contact consent evidence is append-only';
         END;
         $$"#,
        r#"CREATE OR REPLACE FUNCTION reject_contact_interaction_mutation() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF TG_OP = 'DELETE' AND current_setting('actaz.crm_erasure', true) = 'on' THEN
                RETURN NULL;
            END IF;
            IF TG_OP = 'UPDATE' THEN
                IF OLD.summary IS NOT NULL AND NEW.summary IS NULL
                    AND (to_jsonb(OLD) - ARRAY['summary', 'summary_cleared_by_id'])
                        = (to_jsonb(NEW) - ARRAY['summary', 'summary_cleared_by_id'])
                    AND EXISTS (
                        SELECT 1 FROM contact_consents
                        WHERE firm_id = OLD.firm_id AND contact_id = OLD.contact_id
                            AND id = NEW.summary_cleared_by_id
                            AND purpose = 'service_sensitive_data' AND disposition = 'cleared'
                            AND xmin = NEW.xmin
                            AND id::text = current_setting('actaz.contact_interaction_revocation', true)
                    )
                THEN
                    RETURN NEW;
                END IF;
            END IF;
            RAISE EXCEPTION 'Contact interactions are append-only';
         END;
         $$"#,
        r#"CREATE OR REPLACE FUNCTION reject_conflict_clearance_mutation() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF TG_OP = 'DELETE' AND current_setting('actaz.crm_erasure', true) = 'on' THEN
                RETURN NULL;
            END IF;
            RAISE EXCEPTION 'Conflict clearance evidence is append-only';
         END;
         $$"#,
        r#"CREATE OR REPLACE FUNCTION sealed_case_views_append_only() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    today date := (now() AT TIME ZONE 'America/Sao_Paulo')::date;
    cutoff date := ((now() AT TIME ZONE 'America/Sao_Paulo')::date - interval '5 years')::date;
BEGIN
    IF coalesce(current_setting('actaz.erasure', true), '') <> 'on' THEN
        RAISE EXCEPTION 'sealed_case_views is append-only';
    END IF;

    IF TG_OP = 'UPDATE' THEN
        IF OLD.user_pseudonym IS NULL
           AND NEW.user_pseudonym LIKE 'usuario\_removido\_%'
           AND NEW.user_id IS NULL
           AND NEW.id = OLD.id
           AND NEW.firm_id = OLD.firm_id
           AND NEW.legal_case_id = OLD.legal_case_id
           AND NEW.surface = OLD.surface
           AND NEW.viewed_at = OLD.viewed_at THEN
            RETURN NEW;
        END IF;
        RAISE EXCEPTION 'sealed_case_views: only the pseudonymization of a removed user may change a row';
    END IF;

    -- `viewed_at` is a UTC `timestamp without time zone`.
    -- DELETE: only expired rows (5 years after the view, or after the case's final archiving, whichever is later).
    IF to_char(today, 'MM-DD') = '03-01' AND to_char(cutoff - 1, 'MM-DD') = '02-29' THEN
        cutoff := cutoff - 1;
    ELSIF to_char(today, 'MM-DD') = '02-29' THEN
        cutoff := cutoff + 1;
    END IF;
    IF (OLD.viewed_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date < cutoff
       AND NOT EXISTS (
           SELECT 1 FROM legal_cases c
           WHERE c.id = OLD.legal_case_id
             AND NOT (c.status IN ('closed', 'archived') AND c.closed_on IS NOT NULL AND c.closed_on < cutoff)
       ) THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION 'sealed_case_views: row % is still within its retention period (today %)', OLD.id, today;
END $$"#,
    ] {
        tx.query(statement).statement().await?;
    }
    Ok(())
}

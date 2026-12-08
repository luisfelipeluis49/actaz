use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for statement in [
        "ALTER TABLE contact_interactions ALTER COLUMN author_user_id DROP NOT NULL,
         ADD COLUMN channel TEXT",
        "ALTER TABLE follow_ups DROP CONSTRAINT follow_ups_cancel_reason_check,
         ADD CHECK (cancel_reason IN ('replied', 'lost', 'won', 'manual', 'case_opened', 'merged'))",
        // Composite references must be checked after both sides have moved.
        "DO $$
         DECLARE fk record;
         BEGIN
            FOR fk IN SELECT conrelid::regclass AS relation, conname
                FROM pg_constraint
                WHERE contype = 'f'
                  AND confrelid IN ('opportunities'::regclass, 'contact_consents'::regclass, 'contact_interactions'::regclass)
                  AND cardinality(confkey) >= 3
            LOOP
                EXECUTE format('ALTER TABLE %s ALTER CONSTRAINT %I DEFERRABLE INITIALLY IMMEDIATE', fk.relation, fk.conname);
            END LOOP;
         END $$",
        r#"CREATE OR REPLACE FUNCTION reject_contact_consent_mutation() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF TG_OP = 'UPDATE' AND current_setting('actaz.crm_merge', true) = 'on'
               AND (to_jsonb(NEW) - 'contact_id') IS NOT DISTINCT FROM (to_jsonb(OLD) - 'contact_id') THEN
                RETURN NEW;
            END IF;
            IF TG_OP = 'DELETE' AND current_setting('actaz.crm_erasure', true) = 'on' THEN
                RETURN NULL;
            END IF;
            RAISE EXCEPTION 'Contact consent evidence is append-only';
         END;
         $$"#,
        r#"CREATE OR REPLACE FUNCTION reject_contact_interaction_mutation() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF TG_OP = 'UPDATE' AND current_setting('actaz.crm_merge', true) = 'on'
               AND (to_jsonb(NEW) - 'contact_id') IS NOT DISTINCT FROM (to_jsonb(OLD) - 'contact_id') THEN
                RETURN NEW;
            END IF;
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
    ] {
        tx.query(statement).statement().await?;
    }
    Ok(())
}

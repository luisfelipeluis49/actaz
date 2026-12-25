use laravel::db::Transaction;

/// The IP address and browser name of a consent row end after six months (#510, `docs/domain/retention.md`).
///
/// The guard of `contact_consents` was one statement trigger for every write, where `OLD` and `NEW` are empty. To let
/// exactly one change through it must see the row, so `UPDATE` gets a row trigger. It keeps the name that
/// `sealed:rotate-keys` uses. `DELETE` and `TRUNCATE` stay statement triggers, so they behave as before.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for statement in [
        // The `crm_merge` branch now sees the row, so a merge may change `contact_id` and nothing else.
        r#"CREATE OR REPLACE FUNCTION reject_contact_consent_mutation() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF TG_OP = 'UPDATE' THEN
                IF current_setting('actaz.crm_merge', true) = 'on'
                    AND (to_jsonb(NEW) - 'contact_id') = (to_jsonb(OLD) - 'contact_id')
                THEN
                    RETURN NEW;
                END IF;
                IF current_setting('actaz.erasure', true) = 'on'
                    AND NEW.ip_address IS NULL AND NEW.user_agent IS NULL
                    AND (to_jsonb(NEW) - ARRAY['ip_address', 'user_agent'])
                        = (to_jsonb(OLD) - ARRAY['ip_address', 'user_agent'])
                THEN
                    RETURN NEW;
                END IF;
            END IF;
            IF TG_OP = 'DELETE' AND current_setting('actaz.crm_erasure', true) = 'on' THEN
                RETURN NULL;
            END IF;
            RAISE EXCEPTION 'Contact consent evidence is append-only';
         END;
         $$"#,
        "DROP TRIGGER contact_consents_append_only ON contact_consents",
        "CREATE TRIGGER contact_consents_append_only BEFORE UPDATE
         ON contact_consents FOR EACH ROW EXECUTE FUNCTION reject_contact_consent_mutation()",
        "CREATE TRIGGER contact_consents_no_removal BEFORE DELETE OR TRUNCATE
         ON contact_consents FOR EACH STATEMENT EXECUTE FUNCTION reject_contact_consent_mutation()",
        // The daily job looks only at rows that still hold one of the two values.
        "CREATE INDEX contact_consents_origin_idx ON contact_consents (recorded_at)
         WHERE ip_address IS NOT NULL OR user_agent IS NOT NULL",
    ] {
        tx.query(statement).statement().await?;
    }
    Ok(())
}

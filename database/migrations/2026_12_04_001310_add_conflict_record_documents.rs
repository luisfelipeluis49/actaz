use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for statement in [
        "ALTER TABLE crm_conflict_records ADD COLUMN subject_document TEXT",
        "CREATE OR REPLACE FUNCTION protect_crm_conflict_record() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF TG_OP = 'DELETE' AND current_setting('actaz.crm_erasure', true) = 'on' THEN
                RETURN OLD;
            END IF;
            IF TG_OP = 'UPDATE' AND current_setting('actaz.crm_conflict_rotation', true) = 'on'
               AND (to_jsonb(OLD) - ARRAY['subject_name', 'opposing_party_names', 'subject_document',
                                          'subject_document_index', 'opposing_parties'])
                   = (to_jsonb(NEW) - ARRAY['subject_name', 'opposing_party_names', 'subject_document',
                                          'subject_document_index', 'opposing_parties'])
               AND jsonb_path_query_array(OLD.opposing_parties, '$[*].name_key')
                   = jsonb_path_query_array(NEW.opposing_parties, '$[*].name_key') THEN
                RETURN NEW;
            END IF;
            RAISE EXCEPTION 'CRM conflict records are append-only';
         END $$",
    ] {
        tx.query(statement).statement().await?;
    }
    Ok(())
}

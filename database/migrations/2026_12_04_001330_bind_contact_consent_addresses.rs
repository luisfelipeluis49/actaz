use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for statement in [
        "ALTER TABLE contact_consents ADD COLUMN authorized_address TEXT",
        "ALTER TABLE contact_consents DISABLE TRIGGER contact_consents_append_only",
        "UPDATE contact_consents consent
         SET authorized_address = NULLIF(lower(btrim(contact.email)), '')
         FROM contacts contact WHERE contact.firm_id = consent.firm_id AND contact.id = consent.contact_id",
        "ALTER TABLE contact_consents ENABLE TRIGGER contact_consents_append_only",
    ] {
        tx.query(statement).statement().await?;
    }
    Ok(())
}

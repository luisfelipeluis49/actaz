use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE contact_match_keys (
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            contact_id BIGINT NOT NULL,
            kind VARCHAR(16) NOT NULL CHECK (kind IN ('email', 'phone_br', 'phone_wa', 'document')),
            key_index VARCHAR(64) NOT NULL,
            PRIMARY KEY (firm_id, contact_id, kind, key_index),
            FOREIGN KEY (firm_id, contact_id) REFERENCES contacts(firm_id, id) ON DELETE CASCADE
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX contact_match_keys_lookup_idx
         ON contact_match_keys (firm_id, kind, key_index)",
    )
    .statement()
    .await?;

    Ok(())
}

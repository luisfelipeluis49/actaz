use laravel::db::Transaction;

/// Whose e-mail a row of the outbox is, when it goes to a client of the portal (#519). The address itself is encrypted,
/// so without this column nobody can cancel, limit or erase the e-mails of one client.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE mail_outbox ADD COLUMN contact_id BIGINT NULL",
        "ALTER TABLE mail_outbox ADD CONSTRAINT mail_outbox_contact_firm_fk
             FOREIGN KEY (firm_id, contact_id) REFERENCES contacts(firm_id, id) ON DELETE CASCADE",
        "CREATE INDEX mail_outbox_contact_idx ON mail_outbox (firm_id, contact_id, category, id)
             WHERE contact_id IS NOT NULL",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

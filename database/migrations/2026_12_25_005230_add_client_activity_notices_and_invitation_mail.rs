use laravel::db::Transaction;

/// Staff notices about clients and website contacts, and the e-mail behind a portal invitation, so that the contact
/// page can say whether it arrived (#519).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE notification_preferences ADD COLUMN notify_client_activity BOOLEAN NOT NULL DEFAULT true",
        "ALTER TABLE portal_accesses ADD COLUMN invitation_mail_id BIGINT NULL
             REFERENCES mail_outbox(id) ON DELETE SET NULL",
        "CREATE INDEX portal_accesses_invitation_mail_idx ON portal_accesses (invitation_mail_id)
             WHERE invitation_mail_id IS NOT NULL",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE marketing_inquiries (
            id BIGSERIAL PRIMARY KEY,
            name_encrypted TEXT NOT NULL,
            email_encrypted TEXT NOT NULL,
            phone_encrypted TEXT,
            message_encrypted TEXT NOT NULL,
            firm_name VARCHAR(160),
            team_size VARCHAR(16),
            consent_text_version VARCHAR(64) NOT NULL,
            consented_at TIMESTAMPTZ NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .statement()
    .await?;

    tx.query("CREATE INDEX marketing_inquiries_created_at_idx ON marketing_inquiries (created_at DESC)")
        .statement()
        .await?;

    Ok(())
}

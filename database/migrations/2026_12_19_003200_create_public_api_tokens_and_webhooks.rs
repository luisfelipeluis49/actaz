use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    create_personal_access_tokens(tx).await?;
    create_outbound_webhooks(tx).await?;
    create_outbound_webhook_deliveries(tx).await?;
    Ok(())
}

async fn create_personal_access_tokens(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE personal_access_tokens (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            name VARCHAR(120) NOT NULL,
            token_prefix VARCHAR(24) NOT NULL,
            token_hash CHAR(64) NOT NULL UNIQUE,
            scopes JSONB NOT NULL DEFAULT '[]'::jsonb,
            expires_at TIMESTAMPTZ NOT NULL,
            last_used_at TIMESTAMPTZ NULL,
            revoked_at TIMESTAMPTZ NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .statement()
    .await?;

    tx.query("CREATE INDEX personal_access_tokens_prefix_idx ON personal_access_tokens (token_prefix)")
        .statement()
        .await?;
    tx.query("CREATE INDEX personal_access_tokens_firm_user_idx ON personal_access_tokens (firm_id, user_id)")
        .statement()
        .await?;
    Ok(())
}

async fn create_outbound_webhooks(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE outbound_webhooks (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            created_by_user_id BIGINT NOT NULL REFERENCES users(id),
            name VARCHAR(120) NOT NULL,
            url TEXT NOT NULL,
            events JSONB NOT NULL DEFAULT '[]'::jsonb,
            signing_secret_encrypted TEXT NOT NULL,
            previous_secret_encrypted TEXT NULL,
            previous_secret_expires_at TIMESTAMPTZ NULL,
            active BOOLEAN NOT NULL DEFAULT true,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .statement()
    .await?;

    tx.query("CREATE INDEX outbound_webhooks_firm_active_idx ON outbound_webhooks (firm_id, active)")
        .statement()
        .await?;
    Ok(())
}

async fn create_outbound_webhook_deliveries(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE outbound_webhook_deliveries (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            webhook_id BIGINT NOT NULL REFERENCES outbound_webhooks(id) ON DELETE CASCADE,
            event_name VARCHAR(80) NOT NULL,
            delivery_id UUID NOT NULL,
            payload JSONB NOT NULL,
            status VARCHAR(24) NOT NULL DEFAULT 'pending'
                CHECK (status IN ('pending', 'delivered', 'failed')),
            attempts INT NOT NULL DEFAULT 0,
            max_attempts INT NOT NULL DEFAULT 5,
            next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            last_http_status INT NULL,
            last_error TEXT NULL,
            delivered_at TIMESTAMPTZ NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX outbound_webhook_deliveries_due_idx
         ON outbound_webhook_deliveries (status, next_attempt_at)",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX outbound_webhook_deliveries_firm_webhook_idx
         ON outbound_webhook_deliveries (firm_id, webhook_id, id DESC)",
    )
    .statement()
    .await?;
    Ok(())
}

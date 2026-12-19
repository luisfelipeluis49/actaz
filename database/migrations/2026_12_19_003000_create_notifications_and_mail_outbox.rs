use laravel::db::Transaction;

/// Creates `mail_outbox` and `notification_preferences`, and extends `in_app_notifications`
/// with idempotent deduplication and daily-digest tracking (#101).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    create_mail_outbox(tx).await?;
    create_notification_preferences(tx).await?;
    alter_in_app_notifications(tx).await?;
    Ok(())
}

async fn create_mail_outbox(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE mail_outbox (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            recipient_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            recipient_email_encrypted TEXT NOT NULL,
            subject_encrypted TEXT NOT NULL,
            body_encrypted TEXT NOT NULL,
            category VARCHAR(64) NOT NULL,
            dedupe_key VARCHAR(160) NULL,
            status VARCHAR(24) NOT NULL DEFAULT 'pending',
            attempts INTEGER NOT NULL DEFAULT 0,
            max_attempts INTEGER NOT NULL DEFAULT 5,
            next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            sent_at TIMESTAMPTZ NULL,
            last_error TEXT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            CONSTRAINT mail_outbox_status_check
                CHECK (status IN ('pending', 'processing', 'sent', 'failed')),
            CONSTRAINT mail_outbox_attempts_check
                CHECK (attempts >= 0 AND max_attempts >= 1)
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE UNIQUE INDEX mail_outbox_firm_dedupe_idx
         ON mail_outbox (firm_id, dedupe_key)
         WHERE dedupe_key IS NOT NULL",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX mail_outbox_pending_idx
         ON mail_outbox (status, next_attempt_at, id)
         WHERE status = 'pending'",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX mail_outbox_firm_user_idx
         ON mail_outbox (firm_id, recipient_user_id)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX mail_outbox_firm_status_idx
         ON mail_outbox (firm_id, status, updated_at DESC)",
    )
    .statement()
    .await?;

    Ok(())
}

async fn create_notification_preferences(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE notification_preferences (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            delivery_mode VARCHAR(24) NOT NULL DEFAULT 'in_app_only',
            deadline_soft_lead_days INTEGER NOT NULL DEFAULT 3,
            deadline_fatal_lead_days INTEGER NOT NULL DEFAULT 2,
            hearing_lead_hours INTEGER NOT NULL DEFAULT 24,
            notify_publication_reviews BOOLEAN NOT NULL DEFAULT true,
            notify_stagnation_alerts BOOLEAN NOT NULL DEFAULT true,
            notify_deadline_workflow BOOLEAN NOT NULL DEFAULT true,
            notify_deadline_reminders BOOLEAN NOT NULL DEFAULT true,
            notify_calendar_proposals BOOLEAN NOT NULL DEFAULT true,
            notify_hearings BOOLEAN NOT NULL DEFAULT true,
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, user_id),
            CONSTRAINT notification_preferences_delivery_mode_check
                CHECK (delivery_mode IN ('in_app_only', 'email', 'daily_digest')),
            CONSTRAINT notification_preferences_leads_check
                CHECK (
                    deadline_soft_lead_days BETWEEN 1 AND 30
                    AND deadline_fatal_lead_days BETWEEN 1 AND 30
                    AND hearing_lead_hours BETWEEN 1 AND 168
                )
        )",
    )
    .statement()
    .await?;

    Ok(())
}

async fn alter_in_app_notifications(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE in_app_notifications
         ADD COLUMN legal_case_id BIGINT NULL REFERENCES legal_cases(id) ON DELETE CASCADE,
         ADD COLUMN dedupe_key VARCHAR(160) NULL,
         ADD COLUMN digest_sent_at TIMESTAMPTZ NULL",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX in_app_notifications_case_idx
         ON in_app_notifications (firm_id, legal_case_id)
         WHERE legal_case_id IS NOT NULL",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE UNIQUE INDEX in_app_notifications_dedupe_idx
         ON in_app_notifications (firm_id, user_id, dedupe_key)
         WHERE dedupe_key IS NOT NULL",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX in_app_notifications_digest_idx
         ON in_app_notifications (firm_id, user_id, created_at)
         WHERE read_at IS NULL AND digest_sent_at IS NULL",
    )
    .statement()
    .await?;

    Ok(())
}

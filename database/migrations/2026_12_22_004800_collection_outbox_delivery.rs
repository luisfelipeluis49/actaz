use laravel::db::Transaction;

/// Adds the firm-level billing reminder auto-send switch, extends `collection_outbox`
/// with atomic delivery/retry/reason tracking, and allows cancelling pending `mail_outbox` rows (#437).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    alter_firms(tx).await?;
    alter_mail_outbox(tx).await?;
    alter_collection_outbox(tx).await?;
    deactivate_legacy_overdue_whatsapp_reminders(tx).await?;
    Ok(())
}

async fn alter_firms(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE firms ADD COLUMN collection_reminders_auto_send BOOLEAN NOT NULL DEFAULT false")
        .statement()
        .await?;
    Ok(())
}

async fn alter_mail_outbox(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE mail_outbox ADD COLUMN claim_token TEXT NULL")
        .statement()
        .await?;
    tx.query("ALTER TABLE mail_outbox DROP CONSTRAINT IF EXISTS mail_outbox_status_check")
        .statement()
        .await?;
    tx.query(
        "ALTER TABLE mail_outbox ADD CONSTRAINT mail_outbox_status_check
         CHECK (status IN ('pending', 'processing', 'sent', 'failed', 'cancelled'))",
    )
    .statement()
    .await?;
    Ok(())
}

async fn alter_collection_outbox(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE collection_outbox DROP CONSTRAINT IF EXISTS collection_outbox_status_check")
        .statement()
        .await?;
    tx.query(
        "ALTER TABLE collection_outbox
         ADD COLUMN mail_outbox_id BIGINT NULL REFERENCES mail_outbox(id) ON DELETE SET NULL,
         ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
         ADD COLUMN max_attempts INTEGER NOT NULL DEFAULT 5 CHECK (max_attempts >= 1),
         ADD COLUMN next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
         ADD COLUMN claimed_at TIMESTAMPTZ NULL,
         ADD COLUMN claim_token TEXT NULL,
         ADD COLUMN dispatched_at TIMESTAMPTZ NULL,
         ADD COLUMN sent_at TIMESTAMPTZ NULL,
         ADD COLUMN updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
         ADD COLUMN failure_reason TEXT NULL,
         ADD COLUMN snapshot_due_on DATE NULL,
         ADD COLUMN snapshot_outstanding_cents BIGINT NULL,
         ADD COLUMN external_message_id TEXT NULL",
    )
    .statement()
    .await?;
    tx.query(
        "ALTER TABLE collection_outbox ADD CONSTRAINT collection_outbox_status_check
         CHECK (status IN ('pendente', 'processando', 'enfileirado', 'enviado', 'cancelado', 'falhou', 'nao_confirmado'))",
    )
    .statement()
    .await?;
    for sql in [
        "CREATE INDEX collection_outbox_pending_idx
         ON collection_outbox (status, next_attempt_at, id)
         WHERE status IN ('pendente', 'processando')",
        "CREATE INDEX collection_outbox_mail_idx
         ON collection_outbox (firm_id, mail_outbox_id)
         WHERE mail_outbox_id IS NOT NULL",
        "CREATE INDEX collection_outbox_title_channel_idx
         ON collection_outbox (firm_id, title_id, channel, status)",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

pub async fn deactivate_legacy_overdue_whatsapp_reminders(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "UPDATE collection_reminders r
         SET active = false
         WHERE r.channel = 'whatsapp'
           AND r.offset_days > 0
           AND r.active = true
           AND NOT EXISTS (
               SELECT 1 FROM collection_outbox o
               WHERE o.firm_id = r.firm_id AND o.reminder_id = r.id
           )",
    )
    .statement()
    .await?;
    Ok(())
}

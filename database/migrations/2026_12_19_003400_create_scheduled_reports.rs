use laravel::db::Transaction;

/// Creates `scheduled_reports`, `scheduled_report_recipients`, and `scheduled_report_runs`
/// for scheduled management report delivery by e-mail (#222).
///
/// `day_of_week` uses 0 = domingo .. 6 = sábado (`America/Sao_Paulo`).
/// `day_of_month` is capped at 1..=28 so every calendar month has a valid occurrence.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    create_scheduled_reports(tx).await?;
    create_scheduled_report_recipients(tx).await?;
    create_scheduled_report_runs(tx).await?;
    Ok(())
}

async fn create_scheduled_reports(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE scheduled_reports (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            created_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            name VARCHAR(120) NOT NULL,
            report_tab VARCHAR(32) NOT NULL,
            frequency VARCHAR(16) NOT NULL,
            day_of_week SMALLINT NULL,
            day_of_month SMALLINT NULL,
            period_months INTEGER NOT NULL DEFAULT 12,
            responsible_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            paused_at TIMESTAMPTZ NULL,
            last_run_at TIMESTAMPTZ NULL,
            next_run_at TIMESTAMPTZ NOT NULL,
            last_error TEXT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            CONSTRAINT scheduled_reports_tab_check
                CHECK (report_tab IN ('kpis', 'tarefas', 'financeiro', 'conversao', 'perdas', 'exito')),
            CONSTRAINT scheduled_reports_frequency_check
                CHECK (frequency IN ('daily', 'weekly', 'monthly')),
            CONSTRAINT scheduled_reports_day_of_week_check
                CHECK (day_of_week IS NULL OR day_of_week BETWEEN 0 AND 6),
            CONSTRAINT scheduled_reports_day_of_month_check
                CHECK (day_of_month IS NULL OR day_of_month BETWEEN 1 AND 28),
            CONSTRAINT scheduled_reports_period_months_check
                CHECK (period_months BETWEEN 1 AND 36)
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX scheduled_reports_due_idx
         ON scheduled_reports (next_run_at, id)
         WHERE paused_at IS NULL",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX scheduled_reports_firm_idx
         ON scheduled_reports (firm_id, id)",
    )
    .statement()
    .await?;

    Ok(())
}

async fn create_scheduled_report_recipients(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE scheduled_report_recipients (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            scheduled_report_id BIGINT NOT NULL REFERENCES scheduled_reports(id) ON DELETE CASCADE,
            user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            unsubscribed_at TIMESTAMPTZ NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (scheduled_report_id, user_id)
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX scheduled_report_recipients_firm_user_idx
         ON scheduled_report_recipients (firm_id, user_id)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX scheduled_report_recipients_firm_schedule_idx
         ON scheduled_report_recipients (firm_id, scheduled_report_id)",
    )
    .statement()
    .await?;

    Ok(())
}

async fn create_scheduled_report_runs(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE scheduled_report_runs (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            scheduled_report_id BIGINT NOT NULL REFERENCES scheduled_reports(id) ON DELETE CASCADE,
            run_for_date DATE NOT NULL,
            status VARCHAR(24) NOT NULL,
            recipients_enqueued INTEGER NOT NULL DEFAULT 0,
            recipients_skipped INTEGER NOT NULL DEFAULT 0,
            last_error TEXT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (scheduled_report_id, run_for_date),
            CONSTRAINT scheduled_report_runs_status_check
                CHECK (status IN ('enqueued', 'partial', 'skipped', 'failed')),
            CONSTRAINT scheduled_report_runs_counts_check
                CHECK (recipients_enqueued >= 0 AND recipients_skipped >= 0)
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX scheduled_report_runs_firm_schedule_idx
         ON scheduled_report_runs (firm_id, scheduled_report_id, created_at DESC)",
    )
    .statement()
    .await?;

    Ok(())
}

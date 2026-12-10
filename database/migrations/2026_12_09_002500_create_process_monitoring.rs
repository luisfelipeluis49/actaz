//! Public data extraction and monitoring (#70, ADR 0073): one monitor per case (the CNJ number sealed with APP_KEY) and
//! the court movements (andamentos) an aggregator reports for it. Movement text is always encrypted, so sealing or
//! unsealing a case later needs no data migration. Movements never create deadlines.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE process_monitors (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            legal_case_id BIGINT NOT NULL,
            cnj_number_encrypted TEXT NOT NULL,
            tribunal VARCHAR(8) NOT NULL,
            provider VARCHAR(20) NOT NULL,
            active BOOLEAN NOT NULL DEFAULT TRUE,
            last_checked_at TIMESTAMPTZ NULL,
            last_error VARCHAR(40) NULL,
            consecutive_failures INTEGER NOT NULL DEFAULT 0,
            created_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            revision BIGINT NOT NULL DEFAULT 1,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            UNIQUE (firm_id, legal_case_id),
            CONSTRAINT process_monitors_failures_check CHECK (consecutive_failures >= 0),
            CONSTRAINT process_monitors_case_firm_fk
                FOREIGN KEY (firm_id, legal_case_id) REFERENCES legal_cases(firm_id, id) ON DELETE CASCADE
        )",
    )
    .statement()
    .await?;
    tx.query("CREATE INDEX process_monitors_due_idx ON process_monitors (provider, active, last_checked_at)")
        .statement()
        .await?;

    tx.query(
        "CREATE TABLE process_movements (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            monitor_id BIGINT NOT NULL,
            source VARCHAR(20) NOT NULL,
            source_movement_id VARCHAR(160) NOT NULL,
            occurred_at TIMESTAMPTZ NOT NULL,
            code VARCHAR(40) NULL,
            description_encrypted TEXT NOT NULL,
            raw_sha256 VARCHAR(64) NOT NULL,
            status VARCHAR(8) NOT NULL DEFAULT 'nova',
            read_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            triaged_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            handled_at TIMESTAMPTZ NULL,
            revision BIGINT NOT NULL DEFAULT 1,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, source, source_movement_id),
            CONSTRAINT process_movements_status_check CHECK (status IN ('nova', 'lida', 'triada')),
            CONSTRAINT process_movements_sha256_check CHECK (char_length(raw_sha256) = 64),
            CONSTRAINT process_movements_monitor_fk FOREIGN KEY (firm_id, monitor_id)
                REFERENCES process_monitors(firm_id, id) ON DELETE CASCADE
        )",
    )
    .statement()
    .await?;
    tx.query("CREATE INDEX process_movements_monitor_idx ON process_movements (firm_id, monitor_id, occurred_at DESC, id DESC)")
        .statement()
        .await?;
    tx.query("CREATE INDEX process_movements_new_idx ON process_movements (firm_id, status) WHERE status = 'nova'")
        .statement()
        .await?;

    Ok(())
}

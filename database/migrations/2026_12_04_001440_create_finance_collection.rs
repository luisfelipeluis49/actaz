use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE contacts ADD COLUMN timezone TEXT NOT NULL DEFAULT 'America/Sao_Paulo'")
        .statement().await?;
    for sql in [
        "CREATE TABLE finance_title_charges (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL,
            title_id BIGINT NOT NULL,
            multa_bps INTEGER NOT NULL DEFAULT 0 CHECK (multa_bps BETWEEN 0 AND 10000),
            encargos_mode TEXT NOT NULL DEFAULT 'legal' CHECK (encargos_mode IN ('legal','contratual','nenhum')),
            contratual_monthly_bps INTEGER CHECK (contratual_monthly_bps BETWEEN 0 AND 10000),
            collection_task_created_at TIMESTAMPTZ,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, title_id),
            FOREIGN KEY (firm_id, title_id) REFERENCES finance_titles(firm_id, id) ON DELETE RESTRICT,
            CHECK ((encargos_mode = 'contratual') = (contratual_monthly_bps IS NOT NULL))
        )",
        "CREATE TABLE economic_indices (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            series TEXT NOT NULL CHECK (series IN ('ipca','taxa_legal')),
            month DATE NOT NULL CHECK (extract(day FROM month) = 1),
            rate_ppm BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            UNIQUE (firm_id, series, month)
        )",
        "CREATE TABLE collection_reminders (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL,
            title_id BIGINT NOT NULL,
            offset_days SMALLINT NOT NULL CHECK (offset_days BETWEEN -30 AND 30),
            channel TEXT NOT NULL CHECK (channel IN ('email','whatsapp')),
            timezone TEXT NOT NULL DEFAULT 'America/Sao_Paulo',
            scheduled_at TIMESTAMPTZ NOT NULL,
            status TEXT NOT NULL DEFAULT 'agendada' CHECK (status IN ('agendada','sem_destinatario','enfileirada')),
            active BOOLEAN NOT NULL DEFAULT true,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id),
            FOREIGN KEY (firm_id, title_id) REFERENCES finance_titles(firm_id, id) ON DELETE RESTRICT
        )",
        "CREATE UNIQUE INDEX collection_reminders_active_unique ON collection_reminders (firm_id, title_id, offset_days, channel) WHERE active",
        "CREATE INDEX collection_reminders_due ON collection_reminders (scheduled_at, id)",
        "CREATE TABLE collection_outbox (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL,
            reminder_id BIGINT NOT NULL,
            title_id BIGINT NOT NULL,
            contact_id BIGINT NOT NULL,
            channel TEXT NOT NULL CHECK (channel IN ('email','whatsapp')),
            subject TEXT NOT NULL,
            body TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'pendente' CHECK (status IN ('pendente','enviado','cancelado')),
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, reminder_id),
            FOREIGN KEY (firm_id, reminder_id) REFERENCES collection_reminders(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, title_id) REFERENCES finance_titles(firm_id, id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id, contact_id) REFERENCES contacts(firm_id, id) ON DELETE CASCADE
        )",
        "ALTER TABLE tasks ADD COLUMN collection_title_id BIGINT",
        "ALTER TABLE tasks ADD CONSTRAINT tasks_collection_title_fk FOREIGN KEY (firm_id, collection_title_id) REFERENCES finance_titles(firm_id, id) ON DELETE RESTRICT",
        "CREATE UNIQUE INDEX tasks_collection_title_unique ON tasks (firm_id, collection_title_id) WHERE collection_title_id IS NOT NULL",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

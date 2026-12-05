use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE firms DROP CONSTRAINT firms_boleto_gate_check,
            ADD COLUMN boleto_settings_verified_on DATE,
            ADD COLUMN boleto_settings_reference VARCHAR(120),
            ADD COLUMN boleto_dashboard_verified_on DATE,
            ADD COLUMN boleto_dashboard_reference VARCHAR(120),
            ADD COLUMN boleto_serasa_verified_on DATE,
            ADD COLUMN boleto_serasa_reference VARCHAR(120),
            ADD CONSTRAINT firms_boleto_gate_check CHECK
              (NOT boleto_liberado OR
                (boleto_confirmed_on IS NOT NULL AND boleto_confirmation_reference IS NOT NULL
                 AND boleto_settings_verified_on IS NOT NULL AND boleto_settings_reference IS NOT NULL
                 AND boleto_dashboard_verified_on IS NOT NULL AND boleto_dashboard_reference IS NOT NULL
                 AND boleto_serasa_verified_on IS NOT NULL AND boleto_serasa_reference IS NOT NULL)),
            ADD CONSTRAINT firms_boleto_attestation_reference_check CHECK
              ((boleto_confirmation_reference IS NULL OR length(btrim(boleto_confirmation_reference)) BETWEEN 1 AND 120)
               AND (boleto_settings_reference IS NULL OR length(btrim(boleto_settings_reference)) BETWEEN 1 AND 120)
               AND (boleto_dashboard_reference IS NULL OR length(btrim(boleto_dashboard_reference)) BETWEEN 1 AND 120)
               AND (boleto_serasa_reference IS NULL OR length(btrim(boleto_serasa_reference)) BETWEEN 1 AND 120))",
        "ALTER TABLE payment_provider_connections ADD COLUMN provider_account_id TEXT",
        "ALTER TABLE finance_charges DROP CONSTRAINT finance_charges_status_check,
            ADD COLUMN external_reference TEXT,
            ADD COLUMN contact_id BIGINT,
            ADD COLUMN payer_name_encrypted TEXT,
            ADD COLUMN payer_document_encrypted TEXT,
            ADD COLUMN payment_line_encrypted TEXT,
            ADD COLUMN multa_bps_snapshot INTEGER NOT NULL DEFAULT 0 CHECK (multa_bps_snapshot BETWEEN 0 AND 10000),
            ADD COLUMN encargos_mode_snapshot TEXT NOT NULL DEFAULT 'legal' CHECK (encargos_mode_snapshot IN ('legal','contratual','nenhum')),
            ADD COLUMN interest_monthly_bps_snapshot INTEGER NOT NULL DEFAULT 0 CHECK (interest_monthly_bps_snapshot BETWEEN 0 AND 10000),
            ADD COLUMN cancellation_attempts SMALLINT NOT NULL DEFAULT 0,
            ADD COLUMN cancellation_next_attempt_at TIMESTAMPTZ,
            ADD COLUMN cancellation_error_code TEXT,
            ADD COLUMN cancellation_lease_until TIMESTAMPTZ,
            ADD COLUMN provider_creation_lease_until TIMESTAMPTZ,
            ADD COLUMN last_error_code TEXT,
            ADD CONSTRAINT finance_charges_status_check CHECK
              (status IN ('criando','aguardando_dados','pendente','confirmado','recebido','pago_simulado','cancelamento_pendente','cancelado','refundado','requer_conciliacao','erro')),
            ADD CONSTRAINT finance_charges_external_reference_unique UNIQUE (firm_id,connection_id,external_reference),
            ADD CONSTRAINT finance_charges_contact_firm_fk FOREIGN KEY (firm_id,contact_id) REFERENCES contacts(firm_id,id) ON DELETE SET NULL (contact_id)",
        "DROP INDEX finance_charges_one_active_per_title",
        "CREATE UNIQUE INDEX finance_charges_one_active_per_title ON finance_charges(firm_id,title_id)
            WHERE status IN ('criando','aguardando_dados','pendente','confirmado','cancelamento_pendente','requer_conciliacao','erro')",
        "ALTER TABLE payment_webhook_inbox DROP CONSTRAINT payment_webhook_inbox_status_check,
            ADD COLUMN charge_id BIGINT,
            ADD COLUMN processing_lease_until TIMESTAMPTZ,
            ADD CONSTRAINT payment_webhook_inbox_status_check CHECK
              (status IN ('pendente','processando','processado','ignorado','requer_conciliacao','erro')),
            ADD CONSTRAINT payment_webhook_inbox_charge_fk FOREIGN KEY (firm_id,charge_id) REFERENCES finance_charges(firm_id,id) ON DELETE RESTRICT",
        "CREATE INDEX payment_webhook_inbox_claimable ON payment_webhook_inbox(status,next_attempt_at,processing_lease_until,received_at,id)",
        "CREATE TABLE payment_secret_reveals (
            id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            connection_id BIGINT NOT NULL,
            actor_user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            secret_encrypted TEXT NOT NULL,
            expires_at TIMESTAMPTZ NOT NULL DEFAULT (now() + interval '10 minutes'),
            consumed_at TIMESTAMPTZ,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            FOREIGN KEY (firm_id,connection_id) REFERENCES payment_provider_connections(firm_id,id) ON DELETE CASCADE
        )",
        "CREATE INDEX payment_secret_reveals_expiry ON payment_secret_reveals(expires_at)",
        "CREATE TABLE payment_event_tasks (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            provider TEXT NOT NULL,
            provider_payment_id TEXT NOT NULL,
            task_kind TEXT NOT NULL,
            task_id BIGINT NOT NULL,
            charge_id BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id,provider,provider_payment_id,task_kind),
            FOREIGN KEY (firm_id,charge_id) REFERENCES finance_charges(firm_id,id) ON DELETE RESTRICT
        )",
        "ALTER TABLE finance_contact_documents DROP CONSTRAINT finance_contact_documents_firm_id_contact_id_fkey,
            ADD CONSTRAINT finance_contact_documents_firm_contact_fk FOREIGN KEY (firm_id,contact_id)
              REFERENCES contacts(firm_id,id) ON DELETE CASCADE",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

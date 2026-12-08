use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE payment_provider_connections
            ADD COLUMN credential_version BIGINT NOT NULL DEFAULT 1 CHECK (credential_version > 0)",
        "ALTER TABLE finance_charges
            DROP CONSTRAINT finance_charges_status_check,
            ADD COLUMN credential_version_snapshot BIGINT NOT NULL DEFAULT 1 CHECK (credential_version_snapshot > 0),
            ADD COLUMN cancellation_claim_token UUID,
            ADD CONSTRAINT finance_charges_status_check CHECK
              (status IN ('criando','aguardando_dados','pendente','confirmado','recebido','pago_simulado','cancelamento_pendente','cancelado','pago_apos_cancelamento','refundado','requer_conciliacao','erro'))",
        "DROP INDEX finance_charges_one_active_per_title",
        "CREATE UNIQUE INDEX finance_charges_one_active_per_title ON finance_charges(firm_id,title_id)
            WHERE status IN ('criando','aguardando_dados','pendente','confirmado','cancelamento_pendente','requer_conciliacao','erro')",
        "ALTER TABLE payment_webhook_inbox ADD COLUMN claim_token UUID",
        "ALTER TABLE payment_event_tasks
            DROP CONSTRAINT payment_event_tasks_firm_id_provider_provider_payment_id_ta_key,
            ADD CONSTRAINT payment_event_tasks_charge_task_kind_unique UNIQUE (firm_id,charge_id,task_kind)",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

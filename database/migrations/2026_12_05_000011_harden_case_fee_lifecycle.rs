//! Guards fee-title cancellation and records late-protocol confirmations.
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE case_fee_destaque_requests
         ADD COLUMN issuance_already_recorded_confirmed BOOLEAN NOT NULL DEFAULT FALSE",
        "CREATE FUNCTION case_fee_title_cancel_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NEW.status='cancelado' AND OLD.status IS DISTINCT FROM 'cancelado'
                   AND EXISTS (SELECT 1 FROM case_fee_event_titles WHERE firm_id=OLD.firm_id AND finance_title_id=OLD.id)
                   AND COALESCE(current_setting('actaz.case_fee_title_cancel',true),'') <> 'on' THEN
                    RAISE EXCEPTION 'Use o cancelamento do evento de honorários';
                END IF;
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER case_fee_title_cancel_guard BEFORE UPDATE OF status ON finance_titles
            FOR EACH ROW EXECUTE FUNCTION case_fee_title_cancel_guard()",
        "CREATE FUNCTION case_fee_cancel_history_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NEW.stage='cancelado' AND OLD.stage IS DISTINCT FROM 'cancelado'
                   AND EXISTS (SELECT 1 FROM case_fee_event_transitions WHERE firm_id=OLD.firm_id AND event_id=OLD.id AND to_stage='receita_realizada') THEN
                    RAISE EXCEPTION 'realized case fee events cannot be cancelled';
                END IF;
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER case_fee_cancel_history_guard BEFORE UPDATE OF stage ON case_fee_events
            FOR EACH ROW EXECUTE FUNCTION case_fee_cancel_history_guard()",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

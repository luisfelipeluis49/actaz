//! Guards fee-title cancellation and records late-protocol confirmations.
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE case_fee_destaque_requests
         ADD COLUMN IF NOT EXISTS issuance_already_recorded_confirmed BOOLEAN NOT NULL DEFAULT FALSE",
        "DROP TRIGGER IF EXISTS case_fee_title_cancel_guard ON finance_titles",
        "CREATE OR REPLACE FUNCTION case_fee_title_cancel_guard() RETURNS trigger LANGUAGE plpgsql AS $$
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
        "DROP TRIGGER IF EXISTS case_fee_cancel_history_guard ON case_fee_events",
        "CREATE OR REPLACE FUNCTION case_fee_cancel_history_guard() RETURNS trigger LANGUAGE plpgsql AS $$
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
        "CREATE OR REPLACE FUNCTION finance_title_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE nature TEXT; category_code TEXT; expected_nature TEXT; category_active BOOLEAN; account_active BOOLEAN;
            BEGIN
                IF TG_OP='DELETE' THEN RAISE EXCEPTION 'finance titles are retained'; END IF;
                IF TG_OP='INSERT' AND NEW.status IS DISTINCT FROM 'aberto' THEN RAISE EXCEPTION 'new finance titles must start open'; END IF;
                IF TG_OP='UPDATE' AND COALESCE(current_setting('actaz.finance_title_description_rotation',true),'')='on'
                   AND NEW.description IS DISTINCT FROM OLD.description
                   AND (to_jsonb(NEW)-'description')=(to_jsonb(OLD)-'description') THEN RETURN NEW; END IF;
                IF TG_OP='UPDATE' AND (NEW.amount_cents,NEW.kind,NEW.firm_id,NEW.category_id) IS DISTINCT FROM
                   (OLD.amount_cents,OLD.kind,OLD.firm_id,OLD.category_id)
                   AND EXISTS(SELECT 1 FROM finance_title_settlements WHERE firm_id=OLD.firm_id AND title_id=OLD.id)
                THEN RAISE EXCEPTION 'settled title fields are immutable'; END IF;
                IF TG_OP='INSERT' THEN
                    SELECT c.nature,c.code,c.active INTO nature,category_code,category_active
                        FROM finance_categories c WHERE c.firm_id=NEW.firm_id AND c.id=NEW.category_id;
                    expected_nature:=CASE WHEN category_code IN ('sucumbencia_devida_advogado','sucumbencia_pendente_rateio')
                        THEN 'passivo_terceiros' ELSE CASE NEW.kind WHEN 'pagar' THEN 'despesa' WHEN 'receber' THEN 'receita' ELSE '' END END;
                    IF NOT FOUND OR category_active IS DISTINCT FROM TRUE OR nature<>expected_nature
                    THEN RAISE EXCEPTION 'finance title requires an active compatible category'; END IF;
                    IF NEW.default_account_id IS NOT NULL THEN
                        SELECT active INTO account_active FROM finance_accounts WHERE firm_id=NEW.firm_id AND id=NEW.default_account_id;
                        IF account_active IS DISTINCT FROM TRUE THEN RAISE EXCEPTION 'default account must be active'; END IF;
                    END IF;
                END IF;
                IF TG_OP='UPDATE' AND (NEW.kind IS DISTINCT FROM OLD.kind OR NEW.category_id IS DISTINCT FROM OLD.category_id) THEN
                    SELECT c.nature,c.code,c.active INTO nature,category_code,category_active
                        FROM finance_categories c WHERE c.firm_id=NEW.firm_id AND c.id=NEW.category_id;
                    expected_nature:=CASE WHEN category_code IN ('sucumbencia_devida_advogado','sucumbencia_pendente_rateio')
                        THEN 'passivo_terceiros' ELSE CASE NEW.kind WHEN 'pagar' THEN 'despesa' WHEN 'receber' THEN 'receita' ELSE '' END END;
                    IF NOT FOUND OR category_active IS DISTINCT FROM TRUE OR nature<>expected_nature
                    THEN RAISE EXCEPTION 'finance title requires an active compatible category'; END IF;
                END IF;
                IF TG_OP='UPDATE' AND NEW.status IS DISTINCT FROM OLD.status
                   AND COALESCE(current_setting('actaz.finance_title_status',true),'')<>'on' AND NEW.status<>'cancelado'
                THEN RAISE EXCEPTION 'title status is derived from settlements'; END IF;
                IF NEW.status='cancelado' AND OLD.status IS DISTINCT FROM 'cancelado' THEN
                    IF EXISTS(SELECT 1 FROM invoices i WHERE i.firm_id=OLD.firm_id
                        AND (i.receivable_title_id=OLD.id OR i.expense_receivable_title_id=OLD.id) AND i.status<>'cancelada')
                       AND COALESCE(current_setting('actaz.invoice_cancel',true),'')<>'on'
                    THEN RAISE EXCEPTION 'cancele pela fatura'; END IF;
                    IF EXISTS(SELECT 1 FROM finance_title_settlements WHERE firm_id=OLD.firm_id AND title_id=OLD.id
                        AND reversed_by_entry_id IS NULL)
                    THEN RAISE EXCEPTION 'titles with active settlements cannot be cancelled'; END IF;
                END IF;
                RETURN NEW;
            END; $$",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

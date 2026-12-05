use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE contacts ADD COLUMN tax_document_encrypted TEXT")
        .statement().await?;
    tx.query("CREATE OR REPLACE FUNCTION case_expense_receipts_guard() RETURNS trigger LANGUAGE plpgsql AS $$
        DECLARE current_status TEXT; paid_on_value DATE; proceeding_open BOOLEAN; fresh_correction BOOLEAN; retention_elapsed BOOLEAN;
        BEGIN
            IF TG_OP = 'DELETE' THEN
                SELECT status,paid_on INTO current_status,paid_on_value FROM case_expenses WHERE firm_id=OLD.firm_id AND id=OLD.expense_id;
                SELECT finance_tax_proceeding_open INTO proceeding_open FROM firms WHERE id=OLD.firm_id FOR SHARE;
                fresh_correction := current_status='registrada' AND paid_on_value IS NULL
                   AND (OLD.created_at AT TIME ZONE 'America/Sao_Paulo') > (now() AT TIME ZONE 'America/Sao_Paulo')-interval '24 hours'
                   AND NOT EXISTS (SELECT 1 FROM case_expense_payment_links WHERE firm_id=OLD.firm_id AND expense_id=OLD.expense_id)
                   AND NOT EXISTS (SELECT 1 FROM case_expense_title_links WHERE firm_id=OLD.firm_id AND expense_id=OLD.expense_id)
                   AND NOT EXISTS (SELECT 1 FROM case_expense_opponent_reimbursements WHERE firm_id=OLD.firm_id AND expense_id=OLD.expense_id)
                   AND NOT EXISTS (SELECT 1 FROM case_expense_settlement_allocations WHERE firm_id=OLD.firm_id AND expense_id=OLD.expense_id);
                retention_elapsed := (now() AT TIME ZONE 'America/Sao_Paulo')::date >
                    (make_date(EXTRACT(YEAR FROM (OLD.created_at AT TIME ZONE 'America/Sao_Paulo'))::int+6,1,1)-1);
                IF proceeding_open IS TRUE OR NOT (fresh_correction OR retention_elapsed)
                THEN RAISE EXCEPTION 'receipt is protected by its retention period'; END IF;
                RETURN OLD;
            END IF;
            IF current_setting('actaz.case_expense_key_rotation', true) = 'on'
               AND (to_jsonb(NEW) - 'original_name_encrypted' - 'data_key_encrypted') =
                   (to_jsonb(OLD) - 'original_name_encrypted' - 'data_key_encrypted') THEN RETURN NEW; END IF;
            RAISE EXCEPTION 'expense receipt metadata is immutable';
        END;
    $$").statement().await?;
    tx.query("CREATE TABLE case_expense_receipt_deletion_outbox (
        id BIGSERIAL PRIMARY KEY,
        firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
        storage_key TEXT NOT NULL,
        attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
        available_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        locked_until TIMESTAMPTZ,
        created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
        UNIQUE (firm_id, storage_key)
    )").statement().await?;
    tx.query("CREATE INDEX case_expense_receipt_deletion_outbox_pending
        ON case_expense_receipt_deletion_outbox (available_at, id)").statement().await?;
    Ok(())
}

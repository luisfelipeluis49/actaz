use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE FUNCTION validate_client_fund_receipt_reversal() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE receipt_entry BIGINT; receipt_amount BIGINT;
            BEGIN
                SELECT entry_id,gross_cents INTO receipt_entry,receipt_amount
                FROM client_fund_receipts WHERE firm_id=NEW.firm_id AND id=NEW.receipt_id FOR UPDATE;
                IF receipt_entry IS NULL THEN RAISE EXCEPTION 'client fund receipt not found'; END IF;
                IF EXISTS (
                    SELECT 1 FROM client_fund_statement_items i
                    JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
                    WHERE i.firm_id=NEW.firm_id AND i.receipt_id=NEW.receipt_id
                      AND NOT EXISTS (SELECT 1 FROM client_fund_statement_reversals sr
                          WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)
                ) THEN RAISE EXCEPTION 'reverse active client fund statements before reversing the receipt'; END IF;
                IF NOT EXISTS (
                    SELECT 1 FROM finance_entries e WHERE e.firm_id=NEW.firm_id AND e.id=NEW.reversal_entry_id
                      AND e.reverses_entry_id=receipt_entry AND e.amount_cents=receipt_amount AND e.direction='saida'
                ) THEN RAISE EXCEPTION 'receipt reversal must reverse its original liability entry'; END IF;
                RETURN NEW;
            END $$",
    )
    .statement()
    .await?;
    tx.query("CREATE TRIGGER client_fund_receipt_reversal_validate BEFORE INSERT ON client_fund_receipt_reversals FOR EACH ROW EXECUTE FUNCTION validate_client_fund_receipt_reversal()")
        .statement()
        .await?;
    Ok(())
}

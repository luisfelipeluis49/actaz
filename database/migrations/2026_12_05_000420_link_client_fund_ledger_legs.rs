use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE client_fund_statement_items
            ADD COLUMN fee_liability_entry_id BIGINT,
            ADD COLUMN expense_liability_entry_id BIGINT,
            ADD COLUMN tax_liability_entry_id BIGINT,
            ADD CONSTRAINT client_fund_item_fee_liability_entry_fk FOREIGN KEY(firm_id,fee_liability_entry_id) REFERENCES finance_entries(firm_id,id) ON DELETE RESTRICT,
            ADD CONSTRAINT client_fund_item_expense_liability_entry_fk FOREIGN KEY(firm_id,expense_liability_entry_id) REFERENCES finance_entries(firm_id,id) ON DELETE RESTRICT,
            ADD CONSTRAINT client_fund_item_tax_liability_entry_fk FOREIGN KEY(firm_id,tax_liability_entry_id) REFERENCES finance_entries(firm_id,id) ON DELETE RESTRICT,
            ADD CONSTRAINT client_fund_item_net_entry_required CHECK((net_cents=0)=(payout_entry_id IS NULL)),
            ADD CONSTRAINT client_fund_item_fee_liability_required CHECK((fee_cents=0)=(fee_liability_entry_id IS NULL)),
            ADD CONSTRAINT client_fund_item_expense_liability_required CHECK((expense_cents=0)=(expense_liability_entry_id IS NULL)),
            ADD CONSTRAINT client_fund_item_tax_liability_required CHECK((tax_cents=0)=(tax_liability_entry_id IS NULL)),
            ADD CONSTRAINT client_fund_item_ledger_entry_required CHECK(payout_entry_id IS NOT NULL OR fee_liability_entry_id IS NOT NULL OR expense_liability_entry_id IS NOT NULL OR tax_liability_entry_id IS NOT NULL)",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

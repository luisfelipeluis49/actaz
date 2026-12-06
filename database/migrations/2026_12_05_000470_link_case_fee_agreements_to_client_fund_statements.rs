//! Link client-fund fee retention to its immutable case fee agreement basis.
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE client_fund_statement_items ADD COLUMN case_fee_agreement_id BIGINT",
        "ALTER TABLE client_fund_statement_items
            ADD CONSTRAINT client_fund_statement_case_fee_agreement_fk
            FOREIGN KEY(firm_id,case_fee_agreement_id) REFERENCES case_fee_agreements(firm_id,id) ON DELETE RESTRICT",
        "ALTER TABLE client_fund_statement_items
            ADD CONSTRAINT client_fund_statement_fee_basis_check
            CHECK (fee_cents=0 OR ((authorization_id IS NOT NULL) <> (case_fee_agreement_id IS NOT NULL)))",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "CREATE TABLE client_fund_statement_fee_settlements (
            firm_id BIGINT NOT NULL, statement_id BIGINT NOT NULL, title_id BIGINT NOT NULL,
            settlement_id BIGINT NOT NULL, amount_cents BIGINT NOT NULL CHECK(amount_cents > 0),
            PRIMARY KEY(firm_id,statement_id,title_id), UNIQUE(firm_id,settlement_id),
            FOREIGN KEY(firm_id,statement_id) REFERENCES client_fund_statements(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,title_id) REFERENCES finance_titles(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,settlement_id) REFERENCES finance_title_settlements(firm_id,id) ON DELETE RESTRICT
        )",
        "CREATE TRIGGER client_fund_statement_fee_settlements_immutable BEFORE UPDATE OR DELETE ON client_fund_statement_fee_settlements FOR EACH ROW EXECUTE FUNCTION guard_client_fund_immutable()",
        "CREATE TRIGGER client_fund_statement_fee_settlements_no_truncate BEFORE TRUNCATE ON client_fund_statement_fee_settlements FOR EACH STATEMENT EXECUTE FUNCTION guard_client_fund_immutable()",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}

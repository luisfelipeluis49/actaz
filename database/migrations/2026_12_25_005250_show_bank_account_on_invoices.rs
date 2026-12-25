use laravel::db::Transaction;

/// The one bank account of a firm that its invoices tell the client to pay into (#519, ADR 0099).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE finance_accounts
            ADD COLUMN pix_key_encrypted TEXT,
            ADD COLUMN shown_on_invoices BOOLEAN NOT NULL DEFAULT FALSE,
            ADD CONSTRAINT finance_accounts_shown_on_invoices CHECK (
                NOT shown_on_invoices OR (active AND kind='banco' AND (
                    pix_key_encrypted IS NOT NULL
                    OR (COALESCE(bank_code,'')<>'' AND COALESCE(branch,'')<>'' AND account_number_encrypted IS NOT NULL))))",
    )
    .statement()
    .await?;
    tx.query("CREATE UNIQUE INDEX finance_accounts_one_on_invoices ON finance_accounts(firm_id) WHERE shown_on_invoices")
        .statement()
        .await?;
    Ok(())
}

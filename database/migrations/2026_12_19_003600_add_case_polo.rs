use laravel::db::Transaction;

/// Client's side (polo) on a case (#198, ADR 0071). Stored as an enum key with no free text or personal data, so like
/// `outcome`, `status`, `phase` and `cause_value_cents`, it stays unencrypted even on sealed cases.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE legal_cases
         ADD COLUMN client_polo VARCHAR(32) NULL,
         ADD CONSTRAINT legal_cases_client_polo_check CHECK (
             client_polo IS NULL OR client_polo IN ('ativo', 'passivo', 'terceiro')
         )",
    )
    .statement()
    .await?;
    Ok(())
}

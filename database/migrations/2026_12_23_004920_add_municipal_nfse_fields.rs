//! Settings and client data that city NFS-e layouts ask for beyond the national one (#439, ADR 0086).
//! No default: an empty value blocks the emission until the firm answers.

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE firm_nfse_settings
            ADD COLUMN rps_taxation VARCHAR(1) NULL,
            ADD COLUMN own_pis_rate_bps INTEGER NULL
                CHECK (own_pis_rate_bps IS NULL OR own_pis_rate_bps BETWEEN 0 AND 999),
            ADD COLUMN own_cofins_rate_bps INTEGER NULL
                CHECK (own_cofins_rate_bps IS NULL OR own_cofins_rate_bps BETWEEN 0 AND 999)",
    )
    .statement()
    .await?;
    tx.query(
        "ALTER TABLE finance_contact_documents
            ADD COLUMN address_encrypted TEXT NULL,
            ADD COLUMN personal_use BOOLEAN NULL",
    )
    .statement()
    .await?;
    Ok(())
}

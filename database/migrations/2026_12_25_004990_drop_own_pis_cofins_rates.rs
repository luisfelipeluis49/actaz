//! The firm's own PIS and COFINS left the note with the new consumption taxes (#459, ADR 0086).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE firm_nfse_settings
            DROP COLUMN own_pis_rate_bps,
            DROP COLUMN own_cofins_rate_bps",
    )
    .statement()
    .await?;
    Ok(())
}

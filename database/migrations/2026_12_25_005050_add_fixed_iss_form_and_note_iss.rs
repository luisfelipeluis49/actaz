//! How a city accepts the ISS rate of a firm with a fixed ISS, and the ISS of a note beside the one ActaZ calculated
//! (#459, ADR 0086).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Learned from the city's own answers, never typed.
    tx.query(
        "ALTER TABLE firm_nfse_settings
            ADD COLUMN fixed_iss_form TEXT NULL CHECK (fixed_iss_form IN ('zero','five')),
            ADD COLUMN fixed_iss_form_accepted_at TIMESTAMPTZ NULL,
            ADD COLUMN fixed_iss_zero_refused_at TIMESTAMPTZ NULL,
            ADD CONSTRAINT firm_nfse_settings_fixed_iss_form_has_date
                CHECK ((fixed_iss_form IS NULL) = (fixed_iss_form_accepted_at IS NULL))",
    )
    .statement()
    .await?;
    tx.query(
        "ALTER TABLE nfse_documents
            ADD COLUMN announced_iss_cents BIGINT NULL CHECK (announced_iss_cents >= 0),
            ADD COLUMN note_iss_cents BIGINT NULL CHECK (note_iss_cents >= 0)",
    )
    .statement()
    .await?;
    Ok(())
}

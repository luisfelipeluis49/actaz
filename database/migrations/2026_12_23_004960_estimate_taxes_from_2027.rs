//! The tax profile without the rules that ended and without its own copy of the ISS answers (#473, ADR 0072).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    keep_typed_iss_rates(tx).await?;
    // The CHECK constraints that name a dropped column go with it. `iss_fixo` of the firm replaces `iss_mode`. Nothing
    // ever read the withholding defaults, and the CBS and IBS rates come from the law of each year.
    tx.query(
        "ALTER TABLE firm_tax_profiles
            DROP COLUMN iss_mode, DROP COLUMN iss_rate_bps, DROP COLUMN pis_bps, DROP COLUMN cofins_bps,
            DROP COLUMN withholding_defaults,
            ADD CONSTRAINT firm_tax_profiles_rates_check CHECK (
                presumption_bps BETWEEN 0 AND 10000 AND irpj_bps BETWEEN 0 AND 10000
                AND irpj_additional_bps BETWEEN 0 AND 10000 AND csll_bps BETWEEN 0 AND 10000)",
    )
    .statement()
    .await?;
    Ok(())
}

/// A rate that somebody typed in the tax profile and that differs from the firm's rate stays in sight, and the firm
/// chooses. 5% was the default of every profile, so it says nothing.
pub async fn keep_typed_iss_rates(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "UPDATE firms f SET iss_rate_bps = NULL,
            iss_rate_options = array_remove(COALESCE(f.iss_rate_options, ARRAY[f.iss_rate_bps]), NULL) || p.iss_rate_bps
         FROM firm_tax_profiles p
         WHERE p.firm_id = f.id AND p.revision > 1 AND p.iss_mode = 'aliquota' AND NOT f.iss_fixo
            AND p.iss_rate_bps NOT IN (0, 500) AND p.iss_rate_bps IS DISTINCT FROM f.iss_rate_bps
            AND NOT p.iss_rate_bps = ANY(COALESCE(f.iss_rate_options, '{}'))",
    )
    .update()
    .await?;
    Ok(())
}

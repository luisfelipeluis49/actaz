//! What a person who agrees on a fee must know: the fee already includes CBS and IBS (#459, ADR 0086).

use laravel::db;
use serde::Serialize;

use super::fee_split::{SplitRules, split_fee};
use super::issuance::current_sao_paulo_iso;
use super::national_fields::{FIRST_NOTE_DATE, usable_iss_rate};
use super::settings::{FirmNfseSettings, get_settings};
use super::tax_rates::rates_on;
use super::tax_rules::usable_reduction_bps;

const EXAMPLE_FEE_CENTS: i64 = 100_000;

/// The share of an example fee that is CBS and IBS for this firm, in cents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FeeTaxNotice {
    pub fee_cents: String,
    pub tax_cents: String,
}

/// `None` when the firm is in Simples, or has not answered everything that decides the taxes. The screen then warns
/// without a number.
pub async fn fee_tax_notice(firm_id: i64) -> laravel::Result<Option<FeeTaxNotice>> {
    let (tax_regime, iss_fixo) = db::query!("SELECT tax_regime, iss_fixo FROM firms WHERE id = {firm_id}")
        .select_one_as::<(String, bool)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if tax_regime == "simples_nacional" {
        return Ok(None);
    }
    let settings = get_settings(firm_id).await?;
    let now = current_sao_paulo_iso();
    let date = now.get(..10).unwrap_or_default().max(FIRST_NOTE_DATE);
    Ok(example(&settings, iss_fixo, date))
}

fn example(settings: &FirmNfseSettings, iss_fixo: bool, date: &str) -> Option<FeeTaxNotice> {
    settings.op_simp_nac.as_deref().filter(|regime| *regime == "1")?;
    let iss_rate_bps = match iss_fixo || settings.reg_esp_trib == "6" {
        true => None,
        false => Some(usable_iss_rate(settings)?),
    };
    let rules = SplitRules {
        rates: rates_on(date)?,
        iss_rate_bps,
        reduction_bps: usable_reduction_bps(settings)?,
        public_level: None,
    };
    let split = split_fee(EXAMPLE_FEE_CENTS, &rules);
    Some(FeeTaxNotice {
        fee_cents: EXAMPLE_FEE_CENTS.to_string(),
        tax_cents: (split.cbs_cents + split.ibs_cents()).to_string(),
    })
}

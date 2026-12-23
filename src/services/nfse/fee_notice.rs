//! What a person who agrees on a fee must know: the fee already includes CBS and IBS (#459, ADR 0086).

use laravel::db;
use serde::Serialize;

use super::fee_rules::FeeFacts;
use super::fee_split::split_fee;
use super::issuance::current_sao_paulo_iso;
use super::settings::get_settings;
use super::tax_start::tax_start;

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
    let start = tax_start().await?;
    Ok(example(FeeFacts {
        settings: &settings,
        fixed_iss: iss_fixo || settings.reg_esp_trib == "6",
        public_level: None,
        competence_date: now.get(..10).unwrap_or_default().max(start.date()),
        start,
    }))
}

fn example(facts: FeeFacts<'_>) -> Option<FeeTaxNotice> {
    facts.settings.op_simp_nac.as_deref().filter(|regime| *regime == "1")?;
    let split = split_fee(EXAMPLE_FEE_CENTS, &facts.split_rules().ok()?);
    Some(FeeTaxNotice {
        fee_cents: EXAMPLE_FEE_CENTS.to_string(),
        tax_cents: (split.cbs_cents + split.ibs_cents()).to_string(),
    })
}

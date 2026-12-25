use laravel::time::ToSpan;
use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};

use super::calc::{PresumptionIncrease, RULE_VERSION};
use super::profile::{FirmFiscal, TaxProfile};
use super::revenue::{revenue, withholding_warnings};
use super::{REGIME_PRESUMIDO, REGIME_SIMPLES, cents_str, opt_cents_str, presumido, simples};
use super::{firm_fiscal, profile};
use crate::services::nfse::{self, FirmNfseSettings, TaxStart};
use crate::services::signing::sha256_hex;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TaxLine {
    pub tribute: String,
    #[serde(with = "cents_str")]
    pub base_cents: i64,
    /// Rate applied, in parts per million (4.5 % = 45 000). 0 for a fixed amount.
    pub rate_ppm: i64,
    #[serde(with = "cents_str")]
    pub estimated_cents: i64,
    #[serde(with = "cents_str")]
    pub credit_cents: i64,
    #[serde(with = "cents_str")]
    pub net_due_cents: i64,
    #[serde(with = "cents_str")]
    pub excess_credit_cents: i64,
    pub due_on: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct Credits {
    #[serde(with = "cents_str")]
    pub irrf_cents: i64,
    #[serde(with = "cents_str")]
    pub csrf_cents: i64,
    /// CSLL withheld alone. Left out when zero, so that a month confirmed before this field existed keeps its digest.
    #[serde(with = "cents_str", default, skip_serializing_if = "is_zero")]
    pub csll_cents: i64,
    #[serde(with = "cents_str")]
    pub iss_cents: i64,
}

fn is_zero(cents: &i64) -> bool {
    *cents == 0
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Rbt12 {
    #[serde(with = "cents_str")]
    pub cents: i64,
    /// `calculado` (previous 12 months), `informado` (profile override for this month) or `proporcional` (no history:
    /// the month's revenue × 12).
    pub source: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SimplesInfo {
    pub annex: String,
    pub bracket: usize,
    pub nominal_ppm: i64,
    #[serde(with = "cents_str")]
    pub deduction_cents: i64,
    pub effective_ppm: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TaxComputation {
    pub rule_version: String,
    /// `YYYY-MM`.
    pub period: String,
    pub regime: String,
    pub basis: String,
    pub profile_revision: i64,
    #[serde(with = "cents_str")]
    pub gross_revenue_cents: i64,
    /// Services done in the month, the base of CBS, IBS and ISS, when `gross_revenue_cents` is the money received
    /// (Lucro Presumido by cash). Left out otherwise and in a snapshot from before 2026-12-25, when the ISS still
    /// followed the money.
    #[serde(with = "opt_cents_str", default, skip_serializing_if = "Option::is_none")]
    pub services_cents: Option<i64>,
    pub rbt12: Option<Rbt12>,
    pub simples: Option<SimplesInfo>,
    /// Revenue of the month above the limit of LC 224/2025. Left out when there is none, so that the digest of an older
    /// snapshot stays the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presumption_increase: Option<PresumptionIncrease>,
    pub lines: Vec<TaxLine>,
    pub credits: Credits,
    #[serde(with = "cents_str")]
    pub estimated_cents: i64,
    #[serde(with = "cents_str")]
    pub credits_applied_cents: i64,
    #[serde(with = "cents_str")]
    pub net_due_cents: i64,
    #[serde(with = "cents_str")]
    pub excess_credit_cents: i64,
    pub warnings: Vec<String>,
    /// Why there is no estimate; the totals then mean nothing. Left out when there is one, so that the digest of an
    /// older snapshot stays the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_calculated: Option<String>,
}

impl TaxComputation {
    /// What a line follows: CBS, IBS and an ISS with a rate follow the services, whatever the basis of the income taxes
    /// is. An ISS without a rate is a fixed amount per professional and follows neither.
    pub fn basis_of(&self, line: &TaxLine) -> &str {
        match line.tribute.as_str() {
            "iss" if line.rate_ppm == 0 => "valor_fixo",
            "cbs" | "ibs" | "iss" if self.services_cents.is_some() => "competencia",
            _ => &self.basis,
        }
    }

    /// Digest of the exact computed values: what a member saw on the page is what "conferido" stores.
    pub fn digest(&self) -> String {
        sha256_hex(serde_json::to_string(self).unwrap_or_default().as_bytes())
    }
}

pub fn today() -> laravel::Result<Date> {
    Ok(laravel::now().in_tz("America/Sao_Paulo")?.date())
}

/// First day of the current month in America/Sao_Paulo.
pub fn current_month() -> laravel::Result<Date> {
    let today = today()?;
    Date::new(today.year(), today.month(), 1).map_err(|_| laravel::abort(500))
}

pub fn parse_month(value: &str) -> Option<Date> {
    let (year, month) = value.trim().split_once('-')?;
    if year.len() != 4 || month.len() != 2 {
        return None;
    }
    Date::new(year.parse().ok()?, month.parse().ok()?, 1).ok()
}

pub fn month_label(date: Date) -> String {
    format!("{:04}-{:02}", date.year(), date.month())
}

pub(super) fn next_month(date: Date) -> laravel::Result<Date> {
    Date::new(date.year(), date.month(), 1)
        .and_then(|first| first.checked_add(1.month()))
        .map_err(|_| laravel::abort(422))
}

pub(super) fn months_before(date: Date, months: i32) -> laravel::Result<Date> {
    Date::new(date.year(), date.month(), 1)
        .and_then(|first| first.checked_sub(months.months()))
        .map_err(|_| laravel::abort(422))
}

pub(super) fn line(
    tribute: &str,
    base_cents: i64,
    rate_ppm: i64,
    estimated_cents: i64,
    due_on: Option<Date>,
) -> TaxLine {
    TaxLine {
        tribute: tribute.to_owned(),
        base_cents,
        rate_ppm,
        estimated_cents,
        credit_cents: 0,
        net_due_cents: estimated_cents,
        excess_credit_cents: 0,
        due_on: due_on.map(|date| date.to_string()),
    }
}

/// The firm taxes do not apply to a self-employed lawyer, who pays Carnê-Leão instead.
fn not_applicable() -> laravel::Error {
    laravel::abort_with(
        422,
        "Os impostos do escritório não se aplicam a advogado autônomo (Carnê-Leão).",
    )
}

/// The month to estimate and everything that decides its taxes.
pub(super) struct TaxMonth<'a> {
    pub(super) firm_id: i64,
    /// First day of the period.
    pub(super) month: Date,
    pub(super) basis: &'a str,
    pub(super) gross_cents: i64,
    pub(super) credits: Credits,
    pub(super) fiscal: &'a FirmFiscal,
    pub(super) profile: &'a TaxProfile,
    pub(super) settings: &'a FirmNfseSettings,
    pub(super) start: TaxStart,
}

/// Computes the month's estimate. `month` is the first day of the period. Fails with 422 when the module does not apply.
pub async fn compute(firm_id: i64, month: Date) -> laravel::Result<TaxComputation> {
    let fiscal = firm_fiscal(firm_id).await?;
    let regime = fiscal.regime.ok_or_else(not_applicable)?;
    let profile = profile(firm_id).await?;
    let basis = revenue_basis(regime, &fiscal.revenue_recognition, month);
    let current = revenue(firm_id, &basis, month, next_month(month)?).await?;
    let input = TaxMonth {
        firm_id,
        month,
        basis: &basis,
        gross_cents: current.gross_cents.max(0),
        credits: current.credits,
        fiscal: &fiscal,
        profile: &profile,
        settings: &nfse::get_settings(firm_id).await?,
        start: nfse::tax_start().await?,
    };
    let draft = draft(regime, &input).await?;
    let (estimated_cents, credits_applied_cents, net_due_cents, excess_credit_cents) = draft.totals();
    Ok(TaxComputation {
        rule_version: RULE_VERSION.to_owned(),
        period: month_label(month),
        regime: regime.to_owned(),
        gross_revenue_cents: input.gross_cents,
        services_cents: draft.services_cents,
        basis,
        profile_revision: profile.revision,
        rbt12: draft.rbt12,
        simples: draft.simples,
        presumption_increase: draft.presumption_increase,
        lines: draft.lines,
        credits: draft.credits,
        estimated_cents,
        credits_applied_cents,
        net_due_cents,
        excess_credit_cents,
        warnings: draft.warnings.into_iter().map(str::to_owned).collect(),
        not_calculated: draft.not_calculated.map(str::to_owned),
    })
}

/// From 2027 the Simples Nacional has no cash basis, whatever the firm is set to: the base is the revenue earned
/// (art. 16 of Resolução CGSN 140/2018 as written by Resolução CGSN 190/2026).
fn revenue_basis(regime: &str, chosen: &str, month: Date) -> String {
    if regime == REGIME_SIMPLES && month.year() >= 2027 {
        "competencia".to_owned()
    } else {
        chosen.to_owned()
    }
}

/// ActaZ does not have the rules from before the start date, so it does not calculate those months.
async fn draft(regime: &str, input: &TaxMonth<'_>) -> laravel::Result<Draft> {
    if !input.start.covers(&input.month.to_string()) {
        return Ok(Draft::not_calculated("antes_do_inicio"));
    }
    match regime {
        REGIME_SIMPLES => simples::draft(input).await,
        REGIME_PRESUMIDO => presumido::draft(input).await,
        _ => manual_draft(input).await,
    }
}

/// Lucro Real: only the revenue and the withholdings of the month.
async fn manual_draft(input: &TaxMonth<'_>) -> laravel::Result<Draft> {
    let mut warnings = vec!["apuracao_manual"];
    warnings.extend(withholding_warnings(input.firm_id, input.basis, input.month, next_month(input.month)?).await?);
    Ok(Draft {
        credits: input.credits.clone(),
        warnings,
        ..Draft::default()
    })
}

/// The estimate of one regime before the totals are added up. Warnings and reasons are codes; the page has the texts.
#[derive(Default)]
pub(super) struct Draft {
    pub(super) lines: Vec<TaxLine>,
    pub(super) rbt12: Option<Rbt12>,
    pub(super) simples: Option<SimplesInfo>,
    pub(super) presumption_increase: Option<PresumptionIncrease>,
    pub(super) services_cents: Option<i64>,
    pub(super) credits: Credits,
    pub(super) warnings: Vec<&'static str>,
    pub(super) not_calculated: Option<&'static str>,
}

impl Draft {
    pub(super) fn not_calculated(reason: &'static str) -> Self {
        Self {
            not_calculated: Some(reason),
            ..Self::default()
        }
    }

    /// Totals of the lines, in cents: estimate, credits applied, net due and excess credit.
    fn totals(&self) -> (i64, i64, i64, i64) {
        self.lines
            .iter()
            .fold((0, 0, 0, 0), |(estimated, credits, net_due, excess), line| {
                (
                    estimated + line.estimated_cents,
                    credits + line.credit_cents,
                    net_due + line.net_due_cents,
                    excess + line.excess_credit_cents,
                )
            })
    }
}

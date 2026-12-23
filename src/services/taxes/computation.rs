use laravel::time::ToSpan;
use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};

use super::calc;
use super::calc::{PresumidoRates, RULE_VERSION};
use super::profile::TaxProfile;
use super::revenue::{first_revenue_month, revenue};
use super::{REGIME_PRESUMIDO, REGIME_SIMPLES, cents_str, invalid};
use super::{firm_fiscal, profile};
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
    pub rbt12: Option<Rbt12>,
    pub simples: Option<SimplesInfo>,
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
}

impl TaxComputation {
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

fn next_month(date: Date) -> laravel::Result<Date> {
    Date::new(date.year(), date.month(), 1)
        .and_then(|first| first.checked_add(1.month()))
        .map_err(|_| laravel::abort(422))
}

fn months_before(date: Date, months: i32) -> laravel::Result<Date> {
    Date::new(date.year(), date.month(), 1)
        .and_then(|first| first.checked_sub(months.months()))
        .map_err(|_| laravel::abort(422))
}

fn line(tribute: &str, base_cents: i64, rate_ppm: i64, estimated_cents: i64, due_on: Option<Date>) -> TaxLine {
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

/// Credits `available` against a line: the credit never exceeds the estimate, and the rest is returned.
fn credit_line(line: &mut TaxLine, available: i64) -> i64 {
    let used = available.min(line.estimated_cents).max(0);
    line.credit_cents += used;
    line.net_due_cents = line.estimated_cents - line.credit_cents;
    available - used
}

/// Computes the month's estimate. `month` is the first day of the period. Fails with 422 when the module does not apply.
/// The firm taxes do not apply to a self-employed lawyer, who pays Carnê-Leão instead.
fn not_applicable() -> laravel::Error {
    laravel::abort_with(
        422,
        "Os impostos do escritório não se aplicam a advogado autônomo (Carnê-Leão).",
    )
}

pub async fn compute(firm_id: i64, month: Date) -> laravel::Result<TaxComputation> {
    let fiscal = firm_fiscal(firm_id).await?;
    let regime = fiscal.regime.ok_or_else(not_applicable)?;
    let profile = profile(firm_id).await?;
    let basis = fiscal.revenue_recognition.clone();
    let current = revenue(firm_id, &basis, month, next_month(month)?).await?;
    let gross = current.gross_cents.max(0);
    let mut warnings = Vec::new();
    let draft = match regime {
        REGIME_SIMPLES => simples_draft(firm_id, &basis, month, gross, &profile, &mut warnings).await?,
        REGIME_PRESUMIDO => presumido_draft(month, gross, &profile, current.credits, &mut warnings),
        _ => {
            warnings.push("apuracao_manual".to_owned());
            Draft {
                credits: current.credits,
                ..Draft::default()
            }
        }
    };
    let (estimated_cents, credits_applied_cents, net_due_cents, excess_credit_cents) = draft.totals();
    Ok(TaxComputation {
        rule_version: RULE_VERSION.to_owned(),
        period: month_label(month),
        regime: regime.to_owned(),
        basis,
        profile_revision: profile.revision,
        gross_revenue_cents: gross,
        rbt12: draft.rbt12,
        simples: draft.simples,
        lines: draft.lines,
        credits: draft.credits,
        estimated_cents,
        credits_applied_cents,
        net_due_cents,
        excess_credit_cents,
        warnings,
    })
}

/// The estimate of one regime before the totals are added up.
#[derive(Default)]
struct Draft {
    lines: Vec<TaxLine>,
    rbt12: Option<Rbt12>,
    simples: Option<SimplesInfo>,
    credits: Credits,
}

impl Draft {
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

/// Basis points to parts per million (1 bp = 100 ppm).
fn bps_to_ppm(bps: i32) -> i64 {
    i64::from(bps) * 100
}

/// Simples Nacional: one DAS on the month's revenue at the annex rate for the trailing 12 months (RBT12).
async fn simples_draft(
    firm_id: i64,
    basis: &str,
    month: Date,
    gross: i64,
    profile: &TaxProfile,
    warnings: &mut Vec<String>,
) -> laravel::Result<Draft> {
    let rbt = simples_rbt12(firm_id, basis, month, gross, profile, warnings).await?;
    let result = calc::simples_das(&profile.simples_annex, rbt.cents, gross)
        .ok_or_else(|| invalid("simples_annex", "Selecione o anexo III, IV ou V."))?;
    if result.above_limit {
        warnings.push("acima_limite_simples".to_owned());
    }
    if profile.simples_annex == "IV" {
        warnings.push("cpp_fora_do_das".to_owned());
    }
    let simples = SimplesInfo {
        annex: profile.simples_annex.clone(),
        bracket: result.bracket,
        nominal_ppm: result.nominal_ppm,
        deduction_cents: result.deduction_cents,
        effective_ppm: result.effective_ppm,
    };
    let das = line(
        "das",
        gross,
        result.effective_ppm,
        result.das_cents,
        calc::due_date(month, profile.das_due_day),
    );
    // The Simples Nacional collects everything in the DAS: clients do not withhold, so nothing is credited.
    Ok(Draft {
        lines: vec![das],
        rbt12: Some(rbt),
        simples: Some(simples),
        credits: Credits::default(),
    })
}

/// The profile's RBT12 override, when it was entered for this same `month`.
fn rbt12_override(profile: &TaxProfile, month: Date) -> Option<i64> {
    match (&profile.rbt12_override_cents, &profile.rbt12_override_month) {
        (Some(cents), Some(override_month)) if *override_month == month.to_string() => Some(*cents),
        _ => None,
    }
}

/// RBT12: the profile override, else the revenue of the 12 months before `month`, else the month's revenue x 12.
async fn simples_rbt12(
    firm_id: i64,
    basis: &str,
    month: Date,
    gross: i64,
    profile: &TaxProfile,
    warnings: &mut Vec<String>,
) -> laravel::Result<Rbt12> {
    let window_start = months_before(month, 12)?;
    if let Some(cents) = rbt12_override(profile, month) {
        return Ok(Rbt12 {
            cents,
            source: "informado".to_owned(),
        });
    }
    let computed = revenue(firm_id, basis, window_start, month).await?.gross_cents.max(0);
    if computed == 0 && gross > 0 {
        return Ok(Rbt12 {
            cents: gross.saturating_mul(12),
            source: "proporcional".to_owned(),
        });
    }
    let known_since = first_revenue_month(firm_id).await?;
    if known_since.is_none_or(|first| first > window_start) {
        warnings.push("rbt12_historico_curto".to_owned());
    }
    Ok(Rbt12 {
        cents: computed,
        source: "calculado".to_owned(),
    })
}

/// Lucro Presumido: IRPJ, CSLL, PIS, COFINS and ISS, with the withholdings applied as credits.
fn presumido_draft(
    month: Date,
    gross: i64,
    profile: &TaxProfile,
    credits: Credits,
    warnings: &mut Vec<String>,
) -> Draft {
    let result = calc::presumido(gross, &presumido_rates(profile));
    let lines = presumido_lines(month, gross, profile, &result, &credits);
    warnings.push("irpj_csll_trimestral".to_owned());
    Draft {
        lines,
        credits,
        ..Draft::default()
    }
}

fn presumido_rates(profile: &TaxProfile) -> PresumidoRates {
    PresumidoRates {
        presumption_bps: profile.presumption_bps,
        irpj_bps: profile.irpj_bps,
        irpj_additional_bps: profile.irpj_additional_bps,
        irpj_additional_threshold_cents: profile.irpj_additional_threshold_cents,
        csll_bps: profile.csll_bps,
        pis_bps: profile.pis_bps,
        cofins_bps: profile.cofins_bps,
    }
}

/// The six Lucro Presumido lines in order: IRPJ, IRPJ adicional, CSLL, PIS, COFINS, ISS.
fn presumido_lines(
    month: Date,
    gross: i64,
    profile: &TaxProfile,
    result: &calc::PresumidoResult,
    credits: &Credits,
) -> Vec<TaxLine> {
    let darf = calc::due_date(month, profile.darf_due_day);
    let irpj_additional_base = (result.base_cents - profile.irpj_additional_threshold_cents).max(0);
    let iss_estimated = calc::iss(
        gross,
        &profile.iss_mode,
        profile.iss_rate_bps,
        profile.iss_fixed_per_professional_cents,
        profile.iss_professionals_count,
    );
    let (iss_base, iss_rate) = if profile.iss_mode == "aliquota" {
        (gross, bps_to_ppm(profile.iss_rate_bps))
    } else {
        (0, 0)
    };
    let iss_due = calc::due_date(month, profile.iss_due_day);
    let mut lines = [
        tribute("irpj", result.base_cents, profile.irpj_bps, result.irpj_cents, darf),
        tribute(
            "irpj_adicional",
            irpj_additional_base,
            profile.irpj_additional_bps,
            result.irpj_additional_cents,
            darf,
        ),
        tribute("csll", result.base_cents, profile.csll_bps, result.csll_cents, darf),
        tribute("pis", gross, profile.pis_bps, result.pis_cents, darf),
        tribute("cofins", gross, profile.cofins_bps, result.cofins_cents, darf),
        line("iss", iss_base, iss_rate, iss_estimated, iss_due),
    ];
    apply_presumido_credits(&mut lines, credits);
    Vec::from(lines)
}

/// A line whose rate is given in basis points.
fn tribute(name: &str, base_cents: i64, bps: i32, estimated_cents: i64, due_on: Option<Date>) -> TaxLine {
    line(name, base_cents, bps_to_ppm(bps), estimated_cents, due_on)
}

/// Withholdings are credits: IRRF against IRPJ, CSLL against CSLL, CSRF split into CSLL / PIS / COFINS, ISS against
/// ISS.
/// The excess is shown on the first line of its tribute; it is not carried to the next month (known gap).
fn apply_presumido_credits(lines: &mut [TaxLine; 6], credits: &Credits) {
    let [irpj, additional, csll, pis, cofins, iss] = lines;
    let rest = credit_line(irpj, credits.irrf_cents);
    let irrf_excess = credit_line(additional, rest);
    let (csll_part, pis_part, cofins_part) = calc::split_csrf(credits.csrf_cents);
    let csll_excess = credit_line(csll, csll_part + credits.csll_cents);
    let pis_excess = credit_line(pis, pis_part);
    let cofins_excess = credit_line(cofins, cofins_part);
    let iss_excess = credit_line(iss, credits.iss_cents);
    irpj.excess_credit_cents = irrf_excess;
    csll.excess_credit_cents = csll_excess;
    pis.excess_credit_cents = pis_excess;
    cofins.excess_credit_cents = cofins_excess;
    iss.excess_credit_cents = iss_excess;
}

// ---------------------------------------------------------------------------------------------------------------------
// "Conferido" snapshots (append-only)
// ---------------------------------------------------------------------------------------------------------------------

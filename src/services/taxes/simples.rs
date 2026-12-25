//! The DAS of a month in the Simples Nacional, with the tables and the 12-month window of 2027 (#473, ADR 0072).

use super::calc::{self, SIMPLES_SUBLIMIT_CENTS, SIMPLES_TABLES_END};
use super::computation::{Draft, Rbt12, SimplesInfo, TaxMonth, line, months_before};
use super::invalid;
use super::profile::TaxProfile;
use super::revenue::{first_revenue_month, revenue};

/// One DAS on the month's revenue. CBS and IBS are inside it, unless the firm chose to pay them apart.
pub(super) async fn draft(input: &TaxMonth<'_>) -> laravel::Result<Draft> {
    if let Some(reason) = not_calculated_reason(input) {
        return Ok(Draft::not_calculated(reason));
    }
    let mut warnings = base_warnings(input);
    let rbt12 = rbt12(input, &mut warnings).await?;
    let annex = &input.profile.simples_annex;
    let result = calc::simples_das(annex, rbt12.cents, input.gross_cents)
        .ok_or_else(|| invalid("simples_annex", "Selecione o anexo III, IV ou V."))?;
    push_bracket_warnings(&mut warnings, annex, rbt12.cents, result.above_limit);
    let due = calc::due_date(input.month, input.profile.das_due_day);
    // Clients do not withhold from a firm in the Simples, so nothing is credited.
    Ok(Draft {
        lines: vec![line(
            "das",
            input.gross_cents,
            result.effective_ppm,
            result.das_cents,
            due,
        )],
        rbt12: Some(rbt12),
        simples: Some(simples_info(annex, &result)),
        warnings,
        ..Draft::default()
    })
}

/// Checks whether the month cannot be calculated: missing tables (2029+) or IBS/CBS collected outside the DAS.
// TODO(legal): with regApIBSCBSSN option 2 (IBS outside) or 3 (CBS and IBS outside), those shares leave the DAS and
// are paid under the regular regime with purchase credits (LC 214/2025, art. 517; Resolução CGSN 196/2026). ActaZ does
// not track purchase credits and therefore does not estimate hybrid Simples months.
fn not_calculated_reason(input: &TaxMonth<'_>) -> Option<&'static str> {
    if input.month.year() >= SIMPLES_TABLES_END {
        return Some("ano_sem_aliquotas");
    }
    match input.settings.tax_rules.reg_ap_ibscbs_sn.as_deref() {
        Some("2") => Some("simples_ibs_fora_do_das"),
        Some("3") => Some("simples_ibscbs_fora_do_das"),
        _ => None,
    }
}

fn base_warnings(input: &TaxMonth<'_>) -> Vec<&'static str> {
    let mut warnings = Vec::new();
    if input.settings.tax_rules.reg_ap_ibscbs_sn.is_none() {
        warnings.push("simples_opcao_nao_informada");
    }
    // The estimate already uses accrual; the warning is about the setting that still says cash.
    if input.fiscal.revenue_recognition == "caixa" && input.basis == "competencia" {
        warnings.push("simples_regime_caixa");
    }
    warnings
}

fn push_bracket_warnings(warnings: &mut Vec<&'static str>, annex: &str, rbt12_cents: i64, above_limit: bool) {
    if above_limit {
        warnings.push("acima_limite_simples");
    } else if rbt12_cents > SIMPLES_SUBLIMIT_CENTS {
        warnings.push("acima_sublimite_simples");
    }
    if annex == "IV" {
        warnings.push("cpp_fora_do_das");
    }
}

fn simples_info(annex: &str, result: &calc::SimplesResult) -> SimplesInfo {
    SimplesInfo {
        annex: annex.to_owned(),
        bracket: result.bracket,
        nominal_ppm: result.nominal_ppm,
        deduction_cents: result.deduction_cents,
        effective_ppm: result.effective_ppm,
    }
}

/// The profile's RBT12 override, when it was entered for this same month.
fn rbt12_override(profile: &TaxProfile, month: &str) -> Option<i64> {
    match (&profile.rbt12_override_cents, &profile.rbt12_override_month) {
        (Some(cents), Some(override_month)) if override_month == month => Some(*cents),
        _ => None,
    }
}

/// RBT12: the profile override, else the accrual revenue (`competencia`) of the 12 months that end two months before
/// this one, else the month's revenue x 12. The month just before is not in it (LC 123/2006 art. 18 §1º, as in
/// LC 214/2025 art. 517).
async fn rbt12(input: &TaxMonth<'_>, warnings: &mut Vec<&'static str>) -> laravel::Result<Rbt12> {
    if let Some(cents) = rbt12_override(input.profile, &input.month.to_string()) {
        return Ok(Rbt12 {
            cents,
            source: "informado".to_owned(),
        });
    }
    let (from, until) = (months_before(input.month, 13)?, months_before(input.month, 1)?);
    let computed = revenue(input.firm_id, "competencia", from, until)
        .await?
        .gross_cents
        .max(0);
    if computed == 0 && input.gross_cents > 0 {
        return Ok(Rbt12 {
            cents: input.gross_cents.saturating_mul(12),
            source: "proporcional".to_owned(),
        });
    }
    let known_since = first_revenue_month(input.firm_id).await?;
    if known_since.is_none_or(|first| first > from) {
        warnings.push("rbt12_historico_curto");
    }
    Ok(Rbt12 {
        cents: computed,
        source: "calculado".to_owned(),
    })
}

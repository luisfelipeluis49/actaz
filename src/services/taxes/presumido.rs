//! The taxes of a month in the Lucro Presumido under the rules of 2027 (#473, ADR 0072).

use laravel::time::civil::Date;

use super::calc::{self, PRESUMPTION_LIMIT_CENTS, PresumidoRates};
use super::computation::{Credits, Draft, TaxLine, TaxMonth, line, next_month};
use super::revenue::{has_uncalculated_withholding, revenue};
use crate::services::nfse::fee_rules::{FeeFacts, MissingAnswer};
use crate::services::nfse::{SplitRules, split_fee};

/// IRPJ, CSLL, CBS, IBS and ISS, less what clients withheld.
///
/// CBS and IBS follow the services of the month even when the firm recognizes revenue by cash (LC 214/2025 art. 10).
/// The revenue is split like one fee, with the same rules as the note. A sale to a public body has other rates, which
/// this estimate does not separate.
// TODO(legal): no act of the Receita Federal takes the CBS and IBS of the note out of the base of IRPJ and CSLL. The
// full revenue never understates them, and the page says so.
pub(super) async fn draft(input: &TaxMonth<'_>) -> laravel::Result<Draft> {
    let month = input.month.to_string();
    let fixed_iss = input.fiscal.iss_fixo || input.settings.reg_esp_trib == "6";
    let facts = FeeFacts {
        settings: input.settings,
        fixed_iss,
        public_level: None,
        competence_date: &month,
        start: input.start,
    };
    let rules = match facts.split_rules() {
        Ok(rules) => rules,
        Err(missing) => return Ok(Draft::not_calculated(reason(missing))),
    };
    let fixed_iss_cents = calc::fixed_iss(
        input.profile.iss_fixed_per_professional_cents,
        input.profile.iss_professionals_count,
    );
    if fixed_iss && fixed_iss_cents == 0 {
        return Ok(Draft::not_calculated("iss_fixo_sem_valor"));
    }
    let mut lines = Vec::from(income_lines(input));
    lines.extend(consumption_lines(input, &rules).await?);
    lines.push(iss_line(input, &rules, fixed_iss_cents));
    apply_credits(&mut lines, &input.credits);
    Ok(Draft {
        lines,
        credits: input.credits.clone(),
        warnings: warnings(input).await?,
        ..Draft::default()
    })
}

fn reason(missing: MissingAnswer) -> &'static str {
    match missing {
        MissingAnswer::IssRate => "sem_aliquota_iss",
        MissingAnswer::Reduction => "sem_resposta_reducao",
        MissingAnswer::YearRates => "ano_sem_aliquotas",
    }
}

/// IRPJ, its additional and CSLL on the presumed profit.
fn income_lines(input: &TaxMonth<'_>) -> [TaxLine; 3] {
    let profile = input.profile;
    let result = calc::presumido(
        input.gross_cents,
        &PresumidoRates {
            presumption_bps: profile.presumption_bps,
            irpj_bps: profile.irpj_bps,
            irpj_additional_bps: profile.irpj_additional_bps,
            irpj_additional_threshold_cents: profile.irpj_additional_threshold_cents,
            csll_bps: profile.csll_bps,
        },
    );
    let above = (result.base_cents - profile.irpj_additional_threshold_cents).max(0);
    let due = calc::due_date(input.month, profile.darf_due_day);
    let tribute = |name, base, bps: i32, cents| line(name, base, i64::from(bps) * 100, cents, due);
    [
        tribute("irpj", result.base_cents, profile.irpj_bps, result.irpj_cents),
        tribute(
            "irpj_adicional",
            above,
            profile.irpj_additional_bps,
            result.irpj_additional_cents,
        ),
        tribute("csll", result.base_cents, profile.csll_bps, result.csll_cents),
    ]
}

/// CBS and IBS on the services of the month, due on the last business day of the next one (Resolução CGIBS 6/2026 and
/// Decreto 12.955/2026, art. 45).
async fn consumption_lines(input: &TaxMonth<'_>, rules: &SplitRules<'_>) -> laravel::Result<[TaxLine; 2]> {
    let services = if input.basis == "competencia" {
        input.gross_cents
    } else {
        revenue(input.firm_id, "competencia", input.month, next_month(input.month)?)
            .await?
            .gross_cents
    };
    let split = split_fee(services, rules);
    let base = split.service_cents - split.iss_cents;
    let (cbs_ppm, ibs_ppm) = rules.rates_ppm();
    let due = calc::due_date(input.month, 31);
    Ok([
        line("cbs", base, cbs_ppm, split.cbs_cents, due),
        line("ibs", base, ibs_ppm, split.ibs_cents(), due),
    ])
}

/// ISS on the service value, as the note calculates it, or the fixed amount.
fn iss_line(input: &TaxMonth<'_>, rules: &SplitRules<'_>, fixed_cents: i64) -> TaxLine {
    let due: Option<Date> = calc::due_date(input.month, input.profile.iss_due_day);
    let Some(rate_bps) = rules.iss_rate_bps else {
        return line("iss", 0, 0, fixed_cents, due);
    };
    let split = split_fee(input.gross_cents, rules);
    line(
        "iss",
        split.service_cents,
        i64::from(rate_bps) * 100,
        split.iss_cents,
        due,
    )
}

/// Withheld taxes: IRRF against IRPJ and its additional, CSLL against CSLL, ISS against ISS. PIS and COFINS withheld
/// on an old invoice have no tax left to reduce, so they are shown as excess. An excess is not carried to the next
/// month (known gap).
fn apply_credits(lines: &mut [TaxLine], credits: &Credits) {
    let (old_csll, old_rest) = calc::split_csrf(credits.csrf_cents);
    let irrf_left = credit(lines, "irpj", credits.irrf_cents);
    let irrf_excess = credit(lines, "irpj_adicional", irrf_left);
    let csll_excess = credit(lines, "csll", credits.csll_cents + old_csll) + old_rest;
    let iss_excess = credit(lines, "iss", credits.iss_cents);
    for line in lines {
        line.excess_credit_cents = match line.tribute.as_str() {
            "irpj" => irrf_excess,
            "csll" => csll_excess,
            "iss" => iss_excess,
            _ => 0,
        };
    }
}

/// Takes `available` off the line of `tribute`. The credit never exceeds the estimate; the rest is returned.
fn credit(lines: &mut [TaxLine], tribute: &str, available: i64) -> i64 {
    let Some(line) = lines.iter_mut().find(|line| line.tribute == tribute) else {
        return available;
    };
    let used = available.min(line.estimated_cents).max(0);
    line.credit_cents += used;
    line.net_due_cents = line.estimated_cents - line.credit_cents;
    available - used
}

async fn warnings(input: &TaxMonth<'_>) -> laravel::Result<Vec<&'static str>> {
    let mut warnings = vec!["cbs_ibs_sem_creditos", "irpj_csll_base", "irpj_csll_trimestral"];
    let until = next_month(input.month)?;
    let quarter_month = (input.month.month() - 1) / 3 * 3 + 1;
    let quarter = Date::new(input.month.year(), quarter_month, 1).map_err(|_| laravel::abort(500))?;
    let quarter_cents = revenue(input.firm_id, input.basis, quarter, until).await?.gross_cents;
    if quarter_cents > PRESUMPTION_LIMIT_CENTS {
        warnings.push("presuncao_majorada");
    }
    if has_uncalculated_withholding(input.firm_id, input.basis, input.month, until).await? {
        warnings.push("retencao_nao_calculada");
    }
    Ok(warnings)
}

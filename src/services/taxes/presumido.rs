//! The taxes of a month in the Lucro Presumido under the rules of 2027 (#473, ADR 0072).

use laravel::time::civil::Date;

use super::calc::{self, PresumidoRates, PresumptionIncrease, Quarter};
use super::computation::{Credits, Draft, TaxLine, TaxMonth, line, next_month};
use super::revenue::{Revenue, first_revenue_month, revenue, withholding_warnings};
use crate::services::nfse::fee_rules::{FeeFacts, MissingAnswer};
use crate::services::nfse::{SplitRules, split_fee};

/// IRPJ, CSLL, CBS, IBS and ISS, less what clients withheld.
///
/// CBS, IBS and ISS follow the services of the month even when the firm recognizes revenue by cash: the basis chosen
/// for IRPJ and CSLL does not move them (LC 214/2025 art. 10; LC 116/2003 art. 1). The revenue is split like one fee,
/// with the same rules as the note. A sale to a public body has other rates, which this estimate does not separate.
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
    let (excess_cents, year_end_check) = excess_of_month(input).await?;
    let increase = PresumptionIncrease::on(input.month, excess_cents);
    let services = services_of_month(input).await?;
    let mut lines = Vec::from(income_lines(input, increase));
    lines.extend(service_lines(input, &rules, services.gross_cents, fixed_iss_cents));
    let credits = Credits {
        iss_cents: services.credits.iss_cents,
        ..input.credits.clone()
    };
    apply_credits(&mut lines, &credits);
    Ok(Draft {
        lines,
        credits,
        warnings: warnings(input, excess_cents, year_end_check).await?,
        presumption_increase: (excess_cents > 0).then_some(increase),
        services_cents: (input.basis == "caixa").then_some(services.gross_cents),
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
fn income_lines(input: &TaxMonth<'_>, increase: PresumptionIncrease) -> [TaxLine; 3] {
    let profile = input.profile;
    let result = calc::presumido(
        input.gross_cents,
        increase,
        &PresumidoRates {
            presumption_bps: profile.presumption_bps,
            irpj_bps: profile.irpj_bps,
            irpj_additional_bps: profile.irpj_additional_bps,
            irpj_additional_threshold_cents: profile.irpj_additional_threshold_cents,
            csll_bps: profile.csll_bps,
        },
    );
    let above = (result.irpj_base_cents - profile.irpj_additional_threshold_cents).max(0);
    let due = calc::due_date(input.month, profile.darf_due_day);
    let tribute = |name, base, bps: i32, cents| line(name, base, i64::from(bps) * 100, cents, due);
    [
        tribute("irpj", result.irpj_base_cents, profile.irpj_bps, result.irpj_cents),
        tribute(
            "irpj_adicional",
            above,
            profile.irpj_additional_bps,
            result.irpj_additional_cents,
        ),
        tribute("csll", result.csll_base_cents, profile.csll_bps, result.csll_cents),
    ]
}

/// The services done in the month and the taxes withheld on them, paid or not.
async fn services_of_month(input: &TaxMonth<'_>) -> laravel::Result<Revenue> {
    if input.basis == "competencia" {
        return Ok(Revenue {
            gross_cents: input.gross_cents,
            credits: input.credits.clone(),
        });
    }
    let services = revenue(input.firm_id, "competencia", input.month, next_month(input.month)?).await?;
    Ok(Revenue {
        gross_cents: services.gross_cents.max(0),
        ..services
    })
}

/// CBS, IBS and ISS on the services of the month, split as the note splits them. CBS and IBS are due on the last
/// business day of the next month (Resolução CGIBS 6/2026 and Decreto 12.955/2026, art. 45).
fn service_lines(
    input: &TaxMonth<'_>,
    rules: &SplitRules<'_>,
    services_cents: i64,
    fixed_iss_cents: i64,
) -> [TaxLine; 3] {
    let split = split_fee(services_cents, rules);
    let base = split.service_cents - split.iss_cents;
    let (cbs_ppm, ibs_ppm) = rules.rates_ppm();
    let due = calc::due_date(input.month, 31);
    let iss_due = calc::due_date(input.month, input.profile.iss_due_day);
    let iss = match rules.iss_rate_bps {
        Some(bps) => line(
            "iss",
            split.service_cents,
            i64::from(bps) * 100,
            split.iss_cents,
            iss_due,
        ),
        None => line("iss", 0, 0, fixed_iss_cents, iss_due),
    };
    [
        line("cbs", base, cbs_ppm, split.cbs_cents, due),
        line("ibs", base, ibs_ppm, split.ibs_cents(), due),
        iss,
    ]
}

/// Withheld taxes: IRRF against IRPJ and its additional, CSLL against CSLL, ISS against ISS (withheld on the services
/// of the month, like the ISS itself). PIS and COFINS withheld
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

fn first_of(year: i16, month: i8) -> laravel::Result<Date> {
    Date::new(year, month, 1).map_err(|_| laravel::abort(500))
}

/// The revenue of the month above the limit of its quarter, and whether the check of the whole year in the last quarter
/// can give back increase paid in earlier ones (IN RFB 2.305/2025, art. 15 §5º). The months of the year that ActaZ
/// does not calculate count here too.
async fn excess_of_month(input: &TaxMonth<'_>) -> laravel::Result<(i64, bool)> {
    let (year, earlier) = (input.month.year(), (input.month.month() - 1) / 3);
    let start = first_of(year, earlier * 3 + 1)?;
    let standing = calc::quarter_limit(&earlier_quarters(input, earlier).await?);
    let before = revenue(input.firm_id, input.basis, start, input.month)
        .await?
        .gross_cents;
    let through = revenue(input.firm_id, input.basis, start, next_month(input.month)?)
        .await?
        .gross_cents;
    let excess = calc::month_excess(standing.limit_cents, before, through, input.gross_cents);
    let year_end_check = earlier == 3 && standing.earlier_excess_cents > 0 && through < standing.limit_cents;
    Ok((excess, year_end_check))
}

/// Revenue of the first `count` quarters of the year. A quarter is known when ActaZ has revenue from its start or before:
/// without that, a firm that came to ActaZ in the middle of the year would look as if it had not used its limit.
async fn earlier_quarters(input: &TaxMonth<'_>, count: i8) -> laravel::Result<Vec<Quarter>> {
    let known_since = first_revenue_month(input.firm_id).await?;
    let mut quarters = Vec::new();
    for index in 0..count {
        let from = first_of(input.month.year(), index * 3 + 1)?;
        let until = first_of(input.month.year(), index * 3 + 4)?;
        quarters.push(Quarter {
            revenue_cents: revenue(input.firm_id, input.basis, from, until).await?.gross_cents,
            known: known_since.is_some_and(|first| first <= from),
        });
    }
    Ok(quarters)
}

async fn warnings(input: &TaxMonth<'_>, excess_cents: i64, year_end: bool) -> laravel::Result<Vec<&'static str>> {
    let mut warnings = vec!["cbs_ibs_sem_creditos", "irpj_csll_base", "irpj_csll_trimestral"];
    if excess_cents > 0 {
        warnings.push("presuncao_majorada");
    }
    if year_end {
        warnings.push("presuncao_ajuste_anual");
    }
    let until = next_month(input.month)?;
    warnings.extend(withholding_warnings(input.firm_id, input.basis, input.month, until).await?);
    Ok(warnings)
}

use laravel::db::{self};
use laravel::time::ToSpan;
use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};

use super::calc;
use super::calc::{PresumidoRates, RULE_VERSION};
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
    #[serde(with = "cents_str")]
    pub iss_cents: i64,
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

#[derive(Clone, Debug, Default)]
struct Revenue {
    gross_cents: i64,
    credits: Credits,
}

/// Revenue and withholdings of `[from, until)`. Reimbursements, client funds, transfers and personal items never count.
async fn revenue(firm_id: i64, basis: &str, from: Date, until: Date) -> laravel::Result<Revenue> {
    let (from, until) = (from.to_string(), until.to_string());
    if basis == "caixa" {
        let received = db::query!(
            "SELECT COALESCE(sum(CASE WHEN e.direction = 'entrada' THEN e.amount_cents ELSE -e.amount_cents END), 0)::bigint
             FROM finance_entries e JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
             WHERE e.firm_id = {firm_id} AND e.occurred_on >= {from}::date AND e.occurred_on < {until}::date
               AND c.nature = 'receita' AND c.code <> 'reembolso_despesas'"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
        // The cash received is net of the withholdings. Each settled part of an invoice's fee title carries the same
        // share of the withheld amounts, taken from the cumulative settled total so the parts add up exactly.
        let invoices = db::query!(
            "SELECT i.irrf_cents, i.csrf_cents, i.iss_cents, t.amount_cents AS fee_net,
                COALESCE(sum(ev.principal) FILTER (WHERE ev.d < {from}::date), 0)::bigint AS settled_before,
                COALESCE(sum(ev.principal) FILTER (WHERE ev.d < {until}::date), 0)::bigint AS settled_until
             FROM invoices i
             JOIN finance_titles t ON t.firm_id = i.firm_id AND t.id = i.receivable_title_id
             LEFT JOIN LATERAL (
                SELECT e.occurred_on AS d, s.principal_cents AS principal
                  FROM finance_title_settlements s JOIN finance_entries e ON e.firm_id = s.firm_id AND e.id = s.entry_id
                 WHERE s.firm_id = i.firm_id AND s.title_id = i.receivable_title_id
                UNION ALL
                SELECT r.occurred_on, -s.principal_cents
                  FROM finance_title_settlements s JOIN finance_entries r ON r.firm_id = s.firm_id AND r.id = s.reversed_by_entry_id
                 WHERE s.firm_id = i.firm_id AND s.title_id = i.receivable_title_id
             ) ev ON TRUE
             WHERE i.firm_id = {firm_id} AND i.status = 'emitida' AND (i.irrf_cents + i.csrf_cents + i.iss_cents) > 0
             GROUP BY i.id, t.amount_cents"
        )
        .select_as::<(i64, i64, i64, i64, i64, i64)>()
        .await?;
        let mut credits = Credits::default();
        for (irrf, csrf, iss, fee_net, before, until_sum) in invoices {
            let part = |total: i64| {
                calc::round_div(i128::from(until_sum.max(0)) * i128::from(total), i128::from(fee_net))
                    - calc::round_div(i128::from(before.max(0)) * i128::from(total), i128::from(fee_net))
            };
            credits.irrf_cents += part(irrf);
            credits.csrf_cents += part(csrf);
            credits.iss_cents += part(iss);
        }
        let withheld = credits.irrf_cents + credits.csrf_cents + credits.iss_cents;
        Ok(Revenue {
            gross_cents: received + withheld,
            credits,
        })
    } else {
        // Same recognition as the accrual book: invoices by competence, titles without an issued invoice, and entries
        // that are not settlements of a title.
        let gross = db::query!(
            "SELECT (
                COALESCE((SELECT sum(CASE WHEN e.direction = 'entrada' THEN e.amount_cents ELSE -e.amount_cents END)
                   FROM finance_entries e JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
                  WHERE e.firm_id = {firm_id} AND e.competence_month >= {from}::date AND e.competence_month < {until}::date
                    AND c.nature = 'receita' AND c.code <> 'reembolso_despesas'
                    AND NOT EXISTS (SELECT 1 FROM finance_title_settlements s
                                     WHERE s.firm_id = e.firm_id AND (s.entry_id = e.id OR s.reversed_by_entry_id = e.id))), 0)
              + COALESCE((SELECT sum(i.gross_cents) FROM invoices i
                  WHERE i.firm_id = {firm_id} AND i.status = 'emitida'
                    AND i.competence_month >= {from}::date AND i.competence_month < {until}::date), 0)
              + COALESCE((SELECT sum(t.amount_cents) FROM finance_titles t
                   JOIN finance_categories c ON c.firm_id = t.firm_id AND c.id = t.category_id
                  WHERE t.firm_id = {firm_id} AND t.kind = 'receber' AND t.status <> 'cancelado'
                    AND t.competence_month >= {from}::date AND t.competence_month < {until}::date
                    AND c.nature = 'receita' AND c.code <> 'reembolso_despesas'
                    AND NOT EXISTS (SELECT 1 FROM invoices i
                                     WHERE i.firm_id = t.firm_id AND i.receivable_title_id = t.id AND i.status = 'emitida')), 0)
             )::bigint"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
        let (irrf, csrf, iss) = db::query!(
            "SELECT COALESCE(sum(irrf_cents), 0)::bigint, COALESCE(sum(csrf_cents), 0)::bigint, COALESCE(sum(iss_cents), 0)::bigint
             FROM invoices WHERE firm_id = {firm_id} AND status = 'emitida'
               AND competence_month >= {from}::date AND competence_month < {until}::date"
        )
        .select_one_as::<(i64, i64, i64)>()
        .await?
        .unwrap_or((0, 0, 0));
        Ok(Revenue {
            gross_cents: gross,
            credits: Credits {
                irrf_cents: irrf,
                csrf_cents: csrf,
                iss_cents: iss,
            },
        })
    }
}

/// First competence month with any revenue, to tell whether the 12 months before a period are fully known.
async fn first_revenue_month(firm_id: i64) -> laravel::Result<Option<Date>> {
    let first = db::query!(
        "SELECT LEAST(
            (SELECT min(e.competence_month) FROM finance_entries e JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
              WHERE e.firm_id = {firm_id} AND c.nature = 'receita' AND c.code <> 'reembolso_despesas'),
            (SELECT min(i.competence_month) FROM invoices i WHERE i.firm_id = {firm_id} AND i.status = 'emitida'),
            (SELECT min(t.competence_month) FROM finance_titles t WHERE t.firm_id = {firm_id} AND t.kind = 'receber' AND t.status <> 'cancelado')
         )::text"
    )
    .scalar::<Option<String>>()
    .await?
    .flatten();
    Ok(first.and_then(|value| value.parse::<Date>().ok()))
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
pub async fn compute(firm_id: i64, month: Date) -> laravel::Result<TaxComputation> {
    let fiscal = firm_fiscal(firm_id).await?;
    let regime = fiscal.regime.ok_or_else(|| {
        laravel::abort_with(
            422,
            "Os impostos do escritório não se aplicam a advogado autônomo (Carnê-Leão).",
        )
    })?;
    let profile = profile(firm_id).await?;
    let basis = fiscal.revenue_recognition.clone();
    let until = next_month(month)?;
    let current = revenue(firm_id, &basis, month, until).await?;
    let mut warnings = Vec::new();
    let mut lines = Vec::new();
    let mut rbt12 = None;
    let mut simples_info = None;
    let mut credits = current.credits.clone();
    let gross = current.gross_cents.max(0);

    match regime {
        REGIME_SIMPLES => {
            let window_start = months_before(month, 12)?;
            let overridden = match (&profile.rbt12_override_cents, &profile.rbt12_override_month) {
                (Some(cents), Some(override_month)) if *override_month == month.to_string() => Some(*cents),
                _ => None,
            };
            let rbt = if let Some(cents) = overridden {
                Rbt12 {
                    cents,
                    source: "informado".to_owned(),
                }
            } else {
                let computed = revenue(firm_id, &basis, window_start, month).await?.gross_cents.max(0);
                if computed == 0 && gross > 0 {
                    Rbt12 {
                        cents: gross.saturating_mul(12),
                        source: "proporcional".to_owned(),
                    }
                } else {
                    let known_since = first_revenue_month(firm_id).await?;
                    if known_since.is_none_or(|first| first > window_start) {
                        warnings.push("rbt12_historico_curto".to_owned());
                    }
                    Rbt12 {
                        cents: computed,
                        source: "calculado".to_owned(),
                    }
                }
            };
            let result = calc::simples_das(&profile.simples_annex, rbt.cents, gross)
                .ok_or_else(|| invalid("simples_annex", "Selecione o anexo III, IV ou V."))?;
            if result.above_limit {
                warnings.push("acima_limite_simples".to_owned());
            }
            if profile.simples_annex == "IV" {
                warnings.push("cpp_fora_do_das".to_owned());
            }
            simples_info = Some(SimplesInfo {
                annex: profile.simples_annex.clone(),
                bracket: result.bracket,
                nominal_ppm: result.nominal_ppm,
                deduction_cents: result.deduction_cents,
                effective_ppm: result.effective_ppm,
            });
            lines.push(line(
                "das",
                gross,
                result.effective_ppm,
                result.das_cents,
                calc::due_date(month, profile.das_due_day),
            ));
            rbt12 = Some(rbt);
            // The Simples Nacional collects everything in the DAS: clients do not withhold, so nothing is credited.
            credits = Credits::default();
        }
        REGIME_PRESUMIDO => {
            let rates = PresumidoRates {
                presumption_bps: profile.presumption_bps,
                irpj_bps: profile.irpj_bps,
                irpj_additional_bps: profile.irpj_additional_bps,
                irpj_additional_threshold_cents: profile.irpj_additional_threshold_cents,
                csll_bps: profile.csll_bps,
                pis_bps: profile.pis_bps,
                cofins_bps: profile.cofins_bps,
            };
            let result = calc::presumido(gross, &rates);
            let darf = calc::due_date(month, profile.darf_due_day);
            let ppm = |bps: i32| i64::from(bps) * 100;
            let iss_estimated = calc::iss(
                gross,
                &profile.iss_mode,
                profile.iss_rate_bps,
                profile.iss_fixed_per_professional_cents,
                profile.iss_professionals_count,
            );
            let mut irpj = line(
                "irpj",
                result.base_cents,
                ppm(profile.irpj_bps),
                result.irpj_cents,
                darf,
            );
            let mut additional = line(
                "irpj_adicional",
                (result.base_cents - profile.irpj_additional_threshold_cents).max(0),
                ppm(profile.irpj_additional_bps),
                result.irpj_additional_cents,
                darf,
            );
            let mut csll = line(
                "csll",
                result.base_cents,
                ppm(profile.csll_bps),
                result.csll_cents,
                darf,
            );
            let mut pis = line("pis", gross, ppm(profile.pis_bps), result.pis_cents, darf);
            let mut cofins = line("cofins", gross, ppm(profile.cofins_bps), result.cofins_cents, darf);
            let (iss_base, iss_rate) = if profile.iss_mode == "aliquota" {
                (gross, ppm(profile.iss_rate_bps))
            } else {
                (0, 0)
            };
            let mut iss_line = line(
                "iss",
                iss_base,
                iss_rate,
                iss_estimated,
                calc::due_date(month, profile.iss_due_day),
            );
            // Withholdings are credits: IRRF against IRPJ, CSRF split into CSLL / PIS / COFINS, ISS against ISS.
            let rest = credit_line(&mut irpj, credits.irrf_cents);
            let rest = credit_line(&mut additional, rest);
            let irrf_excess = rest;
            let (csll_part, pis_part, cofins_part) = calc::split_csrf(credits.csrf_cents);
            let csll_excess = credit_line(&mut csll, csll_part);
            let pis_excess = credit_line(&mut pis, pis_part);
            let cofins_excess = credit_line(&mut cofins, cofins_part);
            let iss_excess = credit_line(&mut iss_line, credits.iss_cents);
            // The excess is shown on the first line of its tribute; it is not carried to the next month (known gap).
            irpj.excess_credit_cents = irrf_excess;
            csll.excess_credit_cents = csll_excess;
            pis.excess_credit_cents = pis_excess;
            cofins.excess_credit_cents = cofins_excess;
            iss_line.excess_credit_cents = iss_excess;
            lines.extend([irpj, additional, csll, pis, cofins, iss_line]);
            warnings.push("irpj_csll_trimestral".to_owned());
        }
        _ => {
            warnings.push("apuracao_manual".to_owned());
        }
    }

    let estimated_cents = lines.iter().map(|l| l.estimated_cents).sum();
    let credits_applied_cents = lines.iter().map(|l| l.credit_cents).sum();
    let net_due_cents = lines.iter().map(|l| l.net_due_cents).sum();
    let excess_credit_cents = lines.iter().map(|l| l.excess_credit_cents).sum();
    Ok(TaxComputation {
        rule_version: RULE_VERSION.to_owned(),
        period: month_label(month),
        regime: regime.to_owned(),
        basis,
        profile_revision: profile.revision,
        gross_revenue_cents: gross,
        rbt12,
        simples: simples_info,
        lines,
        credits,
        estimated_cents,
        credits_applied_cents,
        net_due_cents,
        excess_credit_cents,
        warnings,
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// "Conferido" snapshots (append-only)
// ---------------------------------------------------------------------------------------------------------------------

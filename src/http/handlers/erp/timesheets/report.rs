use laravel::auth::Authenticated;
use laravel::db::query;
use laravel::http::Download;
use laravel::inertia::{Page, props};
use laravel::prelude::*;
use laravel::time::civil::Date;
use laravel::{db, inertia};
use serde::Serialize;

use super::support::require_admin;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::sealed_case_view::SURFACE_TIMESHEET;
use crate::models::{LegalCase, SealedCaseView, User};
use crate::services::crm_funnel::field_error;
use crate::services::timesheets;
use crate::support::money::Money;

#[laravel::query]
pub struct ReportFilters {
    case_id: Option<i64>,
    from: Option<String>,
    until: Option<String>,
}

pub async fn report(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<ReportFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_admin(&user, ctx.firm.id).await?;
    let case_id = filters
        .case_id
        .ok_or_else(|| field_error("case_id", "Selecione o processo."))?;
    let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    SealedCaseView::record(user.id, &case, SURFACE_TIMESHEET).await?;
    let from = filters.from.unwrap_or_else(|| "1900-01-01".into());
    let until = filters.until.unwrap_or_else(|| "2999-12-31".into());
    from.parse::<Date>()
        .map_err(|_| field_error("from", "Data inicial inválida."))?;
    until
        .parse::<Date>()
        .map_err(|_| field_error("until", "Data final inválida."))?;
    if from > until {
        return Err(field_error("until", "A data final deve ser posterior à inicial."));
    }
    let rows = report_rows(ctx.firm.id, case_id, &from, &until).await?;
    let config = report_config(ctx.firm.id, case_id).await?;
    let report = make_report(ctx.firm.id, case_id, rows, &config).await?;
    Ok(inertia::render(
        "Erp/Timesheets/Report",
        props! { firm => ctx.firm, case_id => case.id, report_title => "Relatório de atividades jurídicas", report => report, from => from, until => until },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn report_csv(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<ReportFilters>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_admin(&user, ctx.firm.id).await?;
    crate::services::export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;
    let case_id = filters
        .case_id
        .ok_or_else(|| field_error("case_id", "Selecione o processo."))?;
    let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    SealedCaseView::record(user.id, &case, SURFACE_TIMESHEET).await?;
    let from = filters.from.unwrap_or_else(|| "1900-01-01".into());
    let until = filters.until.unwrap_or_else(|| "2999-12-31".into());
    from.parse::<Date>()
        .map_err(|_| field_error("from", "Data inicial inválida."))?;
    until
        .parse::<Date>()
        .map_err(|_| field_error("until", "Data final inválida."))?;
    if from > until {
        return Err(field_error("until", "A data final deve ser posterior à inicial."));
    }
    let config = report_config(ctx.firm.id, case_id).await?;
    let rows = report_rows(ctx.firm.id, case_id, &from, &until).await?;
    let report = make_report(ctx.firm.id, case_id, rows, &config).await?;
    let row_count = report.lines.len();
    let csv = report_to_csv(&report);
    crate::services::export_guard::record_export(ctx.firm.id, user.id, "timesheets_csv", row_count).await?;
    Ok(Download::new("relatorio-horas.csv", csv)
        .content_type("text/csv; charset=utf-8")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response())
}

#[derive(db::FromRow)]
struct ReportRow {
    worked_on: Date,
    minutes: i32,
    billable: bool,
    member_name: String,
    band_code: String,
    band_name: String,
    rate_cents: i64,
}

#[derive(Serialize)]
struct ReportLine {
    date: Date,
    description: String,
    minutes: i32,
    billable: bool,
    hours: String,
    band: String,
    member_name: Option<String>,
    rate_cents: Option<String>,
    amount_cents: Option<String>,
}

#[derive(Serialize)]
struct BandSubtotal {
    band: String,
    hours: String,
    rate_cents: String,
    amount_cents: String,
}

#[derive(Serialize)]
struct ReportView {
    lines: Vec<ReportLine>,
    subtotals: Vec<BandSubtotal>,
    total_minutes: i64,
    total_hours: String,
    billable_hours: String,
    non_billable_hours: String,
    total_amount_cents: String,
    masked: bool,
    warning: bool,
}

async fn report_rows(firm_id: i64, case_id: i64, from: &str, until: &str) -> laravel::Result<Vec<ReportRow>> {
    query!(
        "SELECT te.worked_on, te.minutes, te.billable, u.name AS member_name,
            COALESCE(te.band_code_snapshot, rb.code) AS band_code,
            COALESCE((SELECT snap.name FROM rate_bands snap WHERE snap.firm_id = te.firm_id AND snap.code = te.band_code_snapshot), rb.name) AS band_name,
            te.rate_cents_snapshot AS rate_cents
         FROM time_entries te JOIN firm_user fu ON fu.firm_id = te.firm_id AND fu.id = te.membership_id
         JOIN users u ON u.id = fu.user_id JOIN rate_bands rb ON rb.firm_id = fu.firm_id AND rb.id = fu.rate_band_id
         WHERE te.firm_id = {firm_id} AND te.legal_case_id = {case_id} AND te.status IN ('aprovado','faturado')
            AND te.worked_on BETWEEN {from}::date AND {until}::date ORDER BY te.worked_on, te.id"
    ).select_as::<ReportRow>().await
}

#[derive(db::FromRow)]
struct ReportConfig {
    billing_mode: String,
    mask_rates: bool,
}

async fn report_config(firm_id: i64, case_id: i64) -> laravel::Result<ReportConfig> {
    Ok(query!("SELECT billing_mode, mask_rates FROM case_billing_configs WHERE firm_id = {firm_id} AND legal_case_id = {case_id}")
        .select_as::<ReportConfig>().await?.into_iter().next().unwrap_or(ReportConfig { billing_mode: "por_hora".into(), mask_rates: false }))
}

/// Running totals collected while walking the report rows.
#[derive(Default)]
struct ReportAccumulator {
    lines: Vec<ReportLine>,
    total_minutes: i64,
    billable_minutes: i64,
    non_billable_minutes: i64,
    total_amount: i64,
    rate_set: std::collections::BTreeSet<i64>,
    subtotal_map: std::collections::BTreeMap<(String, i64), (String, i64, i64)>,
}

fn accumulate_rows(rows: Vec<ReportRow>, config: &ReportConfig) -> laravel::Result<ReportAccumulator> {
    let mut acc = ReportAccumulator::default();
    for row in rows {
        acc.total_minutes += i64::from(row.minutes);
        if row.billable {
            acc.billable_minutes += i64::from(row.minutes);
        } else {
            acc.non_billable_minutes += i64::from(row.minutes);
        }
        let rate = row.rate_cents;
        let amount = if row.billable {
            timesheets::amount_cents(rate, row.minutes).ok_or_else(|| laravel::abort(422))?
        } else {
            0
        };
        if row.billable {
            acc.total_amount += amount;
            acc.rate_set.insert(rate);
            let subtotal =
                acc.subtotal_map
                    .entry((row.band_code.clone(), rate))
                    .or_insert((row.band_name.clone(), 0, 0));
            subtotal.1 += i64::from(row.minutes);
            subtotal.2 += amount;
        }
        acc.lines.push(report_line(row, config, rate, amount));
    }
    Ok(acc)
}

/// One printed line; band, member and rates are blanked when the case masks rates.
fn report_line(row: ReportRow, config: &ReportConfig, rate: i64, amount: i64) -> ReportLine {
    ReportLine {
        date: row.worked_on,
        // Rule 17: this print/CSV output is prepared for a third party, so internal work notes stay private.
        description: "Atividade jurídica".to_string(),
        minutes: row.minutes,
        billable: row.billable,
        hours: timesheets::format_hours(i64::from(row.minutes)),
        band: if config.mask_rates {
            String::new()
        } else {
            row.band_name
        },
        member_name: if config.mask_rates { None } else { Some(row.member_name) },
        rate_cents: if config.mask_rates {
            None
        } else {
            Some(rate.to_string())
        },
        amount_cents: if config.mask_rates {
            None
        } else {
            Some(amount.to_string())
        },
    }
}

fn band_subtotals(subtotal_map: std::collections::BTreeMap<(String, i64), (String, i64, i64)>) -> Vec<BandSubtotal> {
    subtotal_map
        .into_iter()
        .map(|((_, rate), (band, minutes, amount))| BandSubtotal {
            band,
            hours: timesheets::format_hours(minutes),
            rate_cents: rate.to_string(),
            amount_cents: amount.to_string(),
        })
        .collect()
}

async fn make_report(
    firm_id: i64,
    case_id: i64,
    rows: Vec<ReportRow>,
    config: &ReportConfig,
) -> laravel::Result<ReportView> {
    let mut acc = accumulate_rows(rows, config)?;
    if matches!(config.billing_mode.as_str(), "fixo" | "mensal")
        && let Some(contracted) =
            query!("SELECT contracted_fee_cents FROM legal_cases WHERE firm_id = {firm_id} AND id = {case_id}")
                .scalar::<Option<i64>>()
                .await?
                .flatten()
    {
        acc.total_amount = contracted;
    }
    let warning = config.mask_rates && config.billing_mode == "por_hora" && acc.rate_set.len() > 1;
    Ok(ReportView {
        lines: acc.lines,
        subtotals: if warning {
            band_subtotals(acc.subtotal_map)
        } else {
            Vec::new()
        },
        total_minutes: acc.total_minutes,
        total_hours: timesheets::format_hours(acc.total_minutes),
        billable_hours: timesheets::format_hours(acc.billable_minutes),
        non_billable_hours: timesheets::format_hours(acc.non_billable_minutes),
        total_amount_cents: acc.total_amount.to_string(),
        masked: config.mask_rates,
        warning,
    })
}

/// One CSV line; each cell is escaped by `timesheets::csv_cell`.
fn csv_line(cells: [String; 8]) -> String {
    cells
        .iter()
        .map(|cell| timesheets::csv_cell(cell))
        .collect::<Vec<_>>()
        .join(",")
}

/// An amount in reais, as a person reads it: `1.500,00`. A masked rate stays empty.
fn reais(cents: Option<&str>) -> String {
    let cents = cents.and_then(|cents| cents.parse().ok());
    cents.map_or_else(String::new, |cents| {
        Money::brl(cents).format_pt_br().replacen("R$ ", "", 1)
    })
}

/// Summary row: the label, the hours column and the amount column (last).
fn summary_csv(label: &str, hours: &str, amount: &str) -> String {
    csv_line([label, "", "", "", "", hours, "", amount].map(str::to_owned))
}

fn report_to_csv(report: &ReportView) -> String {
    let mut rows = vec!["Data,Atividade,Tipo de hora,Faixa,Integrante,Horas,Valor por hora,Valor".to_string()];
    for line in &report.lines {
        rows.push(csv_line([
            line.date.to_string(),
            line.description.clone(),
            if line.billable {
                "Faturável".into()
            } else {
                "Não faturável".into()
            },
            line.band.clone(),
            line.member_name.clone().unwrap_or_default(),
            line.hours.clone(),
            reais(line.rate_cents.as_deref()),
            reais(line.amount_cents.as_deref()),
        ]));
    }
    if report.warning {
        for subtotal in &report.subtotals {
            rows.push(csv_line([
                "Subtotal por faixa".to_string(),
                subtotal.band.clone(),
                String::new(),
                subtotal.band.clone(),
                String::new(),
                subtotal.hours.clone(),
                reais(Some(&subtotal.rate_cents)),
                reais(Some(&subtotal.amount_cents)),
            ]));
        }
    }
    rows.push(summary_csv("Total de horas", &report.total_hours, ""));
    rows.push(summary_csv("Horas faturáveis", &report.billable_hours, ""));
    rows.push(summary_csv("Horas não faturáveis", &report.non_billable_hours, ""));
    rows.push(summary_csv("Valor total", "", &reais(Some(&report.total_amount_cents))));
    rows.join("\r\n")
}

pub(super) async fn report_warning(firm_id: i64, case_id: i64) -> laravel::Result<bool> {
    let config = report_config(firm_id, case_id).await?;
    if !config.mask_rates || config.billing_mode != "por_hora" {
        return Ok(false);
    }
    let distinct = query!(
        "SELECT count(DISTINCT COALESCE(o.rate_cents, fu.default_hourly_rate_cents))
         FROM firm_user fu JOIN rate_bands rb ON rb.firm_id = fu.firm_id AND rb.id = fu.rate_band_id
         LEFT JOIN case_rate_overrides o ON o.firm_id = fu.firm_id AND o.legal_case_id = {case_id} AND o.rate_band_id = fu.rate_band_id
         WHERE fu.firm_id = {firm_id} AND COALESCE(o.rate_cents, fu.default_hourly_rate_cents) IS NOT NULL"
    ).scalar::<i64>().await?.unwrap_or_default();
    Ok(distinct > 1)
}

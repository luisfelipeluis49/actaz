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
pub(super) struct ReportRow {
    worked_on: Date,
    minutes: i32,
    billable: bool,
    member_name: String,
    band_code: String,
    band_name: String,
    rate_cents: i64,
}

#[derive(Serialize)]
pub(super) struct ReportLine {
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
pub(super) struct BandSubtotal {
    band: String,
    hours: String,
    rate_cents: String,
    amount_cents: String,
}

#[derive(Serialize)]
pub(super) struct ReportView {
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

pub(super) async fn report_rows(
    firm_id: i64,
    case_id: i64,
    from: &str,
    until: &str,
) -> laravel::Result<Vec<ReportRow>> {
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
pub(super) struct ReportConfig {
    billing_mode: String,
    mask_rates: bool,
}

pub(super) async fn report_config(firm_id: i64, case_id: i64) -> laravel::Result<ReportConfig> {
    Ok(query!("SELECT billing_mode, mask_rates FROM case_billing_configs WHERE firm_id = {firm_id} AND legal_case_id = {case_id}")
        .select_as::<ReportConfig>().await?.into_iter().next().unwrap_or(ReportConfig { billing_mode: "por_hora".into(), mask_rates: false }))
}

pub(super) async fn make_report(
    firm_id: i64,
    case_id: i64,
    rows: Vec<ReportRow>,
    config: &ReportConfig,
) -> laravel::Result<ReportView> {
    let mut lines = Vec::new();
    let mut total_minutes = 0_i64;
    let mut billable_minutes = 0_i64;
    let mut non_billable_minutes = 0_i64;
    let mut total_amount = 0_i64;
    let mut rate_set = std::collections::BTreeSet::new();
    let mut subtotal_map: std::collections::BTreeMap<(String, i64), (String, i64, i64)> = Default::default();
    for row in rows {
        total_minutes += i64::from(row.minutes);
        if row.billable {
            billable_minutes += i64::from(row.minutes);
        } else {
            non_billable_minutes += i64::from(row.minutes);
        }
        let rate = row.rate_cents;
        let amount = if row.billable {
            timesheets::amount_cents(rate, row.minutes).ok_or_else(|| laravel::abort(422))?
        } else {
            0
        };
        if row.billable {
            total_amount += amount;
            rate_set.insert(rate);
            let subtotal = subtotal_map
                .entry((row.band_code.clone(), rate))
                .or_insert((row.band_name.clone(), 0, 0));
            subtotal.1 += i64::from(row.minutes);
            subtotal.2 += amount;
        }
        lines.push(ReportLine {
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
        });
    }
    if matches!(config.billing_mode.as_str(), "fixo" | "mensal")
        && let Some(contracted) =
            query!("SELECT contracted_fee_cents FROM legal_cases WHERE firm_id = {firm_id} AND id = {case_id}")
                .scalar::<Option<i64>>()
                .await?
                .flatten()
    {
        total_amount = contracted;
    }
    let band_subtotals = subtotal_map
        .into_iter()
        .map(|((_, rate), (band, minutes, amount))| BandSubtotal {
            band,
            hours: timesheets::format_hours(minutes),
            rate_cents: rate.to_string(),
            amount_cents: amount.to_string(),
        })
        .collect();
    let warning = config.mask_rates && config.billing_mode == "por_hora" && rate_set.len() > 1;
    Ok(ReportView {
        lines,
        subtotals: if warning { band_subtotals } else { Vec::new() },
        total_minutes,
        total_hours: timesheets::format_hours(total_minutes),
        billable_hours: timesheets::format_hours(billable_minutes),
        non_billable_hours: timesheets::format_hours(non_billable_minutes),
        total_amount_cents: total_amount.to_string(),
        masked: config.mask_rates,
        warning,
    })
}

pub(super) fn report_to_csv(report: &ReportView) -> String {
    let mut rows = vec!["Data,Atividade,Tipo de hora,Faixa,Integrante,Horas,Valor por hora,Valor".to_string()];
    for line in &report.lines {
        rows.push(
            [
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
                line.rate_cents.clone().unwrap_or_default(),
                line.amount_cents.clone().unwrap_or_default(),
            ]
            .iter()
            .map(|cell| timesheets::csv_cell(cell))
            .collect::<Vec<_>>()
            .join(","),
        );
    }
    if report.warning {
        for subtotal in &report.subtotals {
            rows.push(
                [
                    "Subtotal por faixa".to_string(),
                    subtotal.band.clone(),
                    String::new(),
                    subtotal.band.clone(),
                    String::new(),
                    subtotal.hours.clone(),
                    subtotal.rate_cents.clone(),
                    subtotal.amount_cents.clone(),
                ]
                .iter()
                .map(|cell| timesheets::csv_cell(cell))
                .collect::<Vec<_>>()
                .join(","),
            );
        }
    }
    rows.push(
        [
            "Total de horas".to_string(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            report.total_hours.clone(),
            String::new(),
            String::new(),
        ]
        .iter()
        .map(|cell| timesheets::csv_cell(cell))
        .collect::<Vec<_>>()
        .join(","),
    );
    rows.push(
        [
            "Horas faturáveis".to_string(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            report.billable_hours.clone(),
            String::new(),
            String::new(),
        ]
        .iter()
        .map(|cell| timesheets::csv_cell(cell))
        .collect::<Vec<_>>()
        .join(","),
    );
    rows.push(
        [
            "Horas não faturáveis".to_string(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            report.non_billable_hours.clone(),
            String::new(),
            String::new(),
        ]
        .iter()
        .map(|cell| timesheets::csv_cell(cell))
        .collect::<Vec<_>>()
        .join(","),
    );
    rows.push(
        [
            "Valor total".to_string(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            report.total_amount_cents.clone(),
        ]
        .iter()
        .map(|cell| timesheets::csv_cell(cell))
        .collect::<Vec<_>>()
        .join(","),
    );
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

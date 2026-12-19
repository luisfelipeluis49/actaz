//! Management reports for firm admins (#73, ADR 0069). Read-only aggregation over data that already exists: CRM
//! conversion and losses (`crm_reports`), cases, tasks and receivable titles. Every query is firm-scoped. Case-linked
//! rows are dropped through `LegalCase::visible_to` before any count, so a sealed or confidential case the viewer
//! cannot see changes no total. Output holds counts, sums, enum keys and member names only: no client names and no
//! case titles. Money stays in integer cents.

use laravel::db::{self, query};
use laravel::time::civil::{self, Date};
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::Value;

use crate::services::crm_reports::{self, Filters, RawFilters};

mod finance;
mod funnel;
mod operational;
pub mod schedules;

use finance::finance;
use funnel::{conversion, losses, success_rate};
use operational::{kpis, tasks};

/// Permission for every report tab (seeded; Administrator holds it).
pub const PERMISSION: &str = "relatorios.ver";
/// The Financeiro tab also needs the finance read permission.
pub const FINANCE_PERMISSION: &str = "finance.view";
/// The Taxa de êxito tab also needs the jurimetrics permission, since it shows the same aggregation (#71).
pub const JURIMETRICS_PERMISSION: &str = "jurimetria.ver";
/// Tabs in display order. `exito` is the Taxa de êxito tab (#71, ADR 0071).
pub const TABS: [&str; 6] = ["kpis", "tarefas", "financeiro", "conversao", "perdas", "exito"];

/// Raw query-string values. Blank values arrive as `None`.
#[laravel::query]
pub struct ReportQuery {
    /// `AAAA-MM`, inclusive. Defaults to the 12 months ending in `ate`.
    pub de: Option<String>,
    /// `AAAA-MM`, inclusive. Defaults to the current month.
    pub ate: Option<String>,
    /// A firm member's user id. Applies to KPIs and Tarefas only.
    pub responsavel: Option<String>,
    /// One of [`TABS`]. Defaults to `kpis`.
    pub aba: Option<String>,
}

/// One metric card above a tab's table.
#[derive(Serialize, Clone)]
pub struct Metric {
    pub label: &'static str,
    pub format: &'static str,
    pub value: Value,
}

/// One table column. `format` tells the page how to show the value: `text`, `int`, `brl` (cents), `pct_bp`
/// (basis points), `days`.
#[derive(Serialize, Clone)]
pub struct Column {
    pub label: &'static str,
    pub format: &'static str,
}

/// A tab's result. The same shape feeds the page and the CSV export.
#[derive(Serialize)]
pub struct TabReport {
    pub metrics: Vec<Metric>,
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Value>>,
}

/// Resolved period: `from` and `until` are the half-open date range; `filters` is the CRM month range.
pub struct Period {
    pub filters: Filters,
    pub from: Date,
    pub until: Date,
}

/// Parses `de` / `ate` through the CRM month rules (span capped at 36 months) and returns the half-open day range.
pub fn parse_period(raw: &ReportQuery, current_month: Date) -> Result<Period, InvalidInput> {
    let crm_raw = RawFilters {
        de: raw.de.clone(),
        ate: raw.ate.clone(),
        area: None,
        canal: None,
    };
    let filters = crm_reports::parse_filters(&crm_raw, current_month)?;
    let until = next_month(filters.to);
    Ok(Period {
        from: filters.from,
        until,
        filters,
    })
}

/// The first day of the month after `month`.
fn next_month(month: Date) -> Date {
    if month.month() == 12 {
        civil::date(month.year() + 1, 1, 1)
    } else {
        civil::date(month.year(), month.month() + 1, 1)
    }
}

/// Parses the optional responsible member. Blank means every member; a non-number is rejected.
pub fn parse_responsible(raw: &ReportQuery) -> Result<Option<i64>, InvalidInput> {
    match raw.responsavel.as_deref() {
        None => Ok(None),
        Some(value) => value.parse::<i64>().map(Some).map_err(|_| {
            let mut errors = InvalidInput::new();
            errors.add("responsavel", "Selecione um responsável válido.");
            errors
        }),
    }
}

/// Builds one tab. Callers check the tab name and the permissions first.
pub async fn build(
    user_id: i64,
    firm_id: i64,
    tab: &str,
    period: &Period,
    responsible: Option<i64>,
    today: Date,
) -> laravel::Result<TabReport> {
    match tab {
        "kpis" => kpis(user_id, firm_id, period, responsible, today).await,
        "tarefas" => tasks(user_id, firm_id, period, responsible, today).await,
        "financeiro" => finance(user_id, firm_id, period).await,
        "conversao" => conversion(firm_id, period).await,
        "perdas" => losses(firm_id, period).await,
        "exito" => Box::pin(success_rate(user_id, firm_id, period, responsible)).await,
        _ => Err(laravel::abort(404)),
    }
}

/// Members for the responsible filter, as `(user id, name)`.
pub async fn members(firm_id: i64) -> laravel::Result<Vec<(i64, String)>> {
    let rows = query!(
        "SELECT fu.user_id AS id, u.name FROM firm_user fu JOIN users u ON u.id = fu.user_id
         WHERE fu.firm_id = {firm_id} AND fu.active ORDER BY u.name"
    )
    .select_as::<MemberRow>()
    .await?;
    Ok(rows.into_iter().map(|row| (row.id, row.name)).collect())
}

/// Whole days from `from` to `to`, zero when `from` is later.
fn age_in_days(from: Date, to: Date) -> i64 {
    let days = to.since(from).map(|span| i64::from(span.get_days())).unwrap_or(0);
    days.max(0)
}

/// CSV body for a tab: pt-BR headers, text cells neutralised against formula injection, numbers unquoted.
pub fn to_csv(report: &TabReport) -> String {
    let mut lines = vec![
        report
            .columns
            .iter()
            .map(|column| crate::services::export_guard::csv_cell(column.label))
            .collect::<Vec<_>>()
            .join(","),
    ];
    for row in &report.rows {
        lines.push(
            row.iter()
                .map(|cell| match cell {
                    Value::String(text) => crate::services::export_guard::csv_cell(text),
                    Value::Null => String::new(),
                    other => other.to_string(),
                })
                .collect::<Vec<_>>()
                .join(","),
        );
    }
    lines.join("\r\n") + "\r\n"
}

#[derive(db::FromRow)]
struct MemberRow {
    id: i64,
    name: String,
}

pub fn today() -> laravel::Result<Date> {
    crate::services::retention::today()
}

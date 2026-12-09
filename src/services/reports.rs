//! Management reports for firm admins (#73, ADR 0069). Read-only aggregation over data that already exists: CRM
//! conversion and losses (`crm_reports`), cases, tasks and receivable titles. Every query is firm-scoped. Case-linked
//! rows are dropped through `LegalCase::visible_to` before any count, so a sealed or confidential case the viewer
//! cannot see changes no total. Output holds counts, sums, enum keys and member names only: no client names and no
//! case titles. Money stays in integer cents.

use std::collections::{BTreeMap, HashSet};

use laravel::db::{self, query};
use laravel::time::civil::{self, Date};
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::{Value, json};

use crate::models::{LegalCase, Task};
use crate::services::crm_reports::{self, Filters, RawFilters};
use crate::services::follow_ups::sao_paulo_date;
use crate::services::jurimetrics;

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

/// The firm's cases this user may see. Everything case-linked goes through this set.
async fn visible_cases(user_id: i64, firm_id: i64) -> laravel::Result<Vec<LegalCase>> {
    LegalCase::query()
        .filter(LegalCase::visible_to(user_id, firm_id))
        .get()
        .await
}

async fn kpis(
    user_id: i64,
    firm_id: i64,
    period: &Period,
    responsible: Option<i64>,
    today: Date,
) -> laravel::Result<TabReport> {
    let cases: Vec<LegalCase> = visible_cases(user_id, firm_id)
        .await?
        .into_iter()
        .filter(|case| responsible.is_none_or(|id| case.responsible_user_id == Some(id)))
        .collect();
    let open: Vec<&LegalCase> = cases
        .iter()
        .filter(|case| matches!(case.status.as_str(), "active" | "suspended"))
        .collect();
    let contracts = open.iter().filter(|case| case.contracted_fee_cents.is_some()).count();
    let ages: Vec<i64> = open
        .iter()
        .filter_map(|case| case.opened_on)
        .map(|opened| age_in_days(opened, today))
        .collect();
    let average_age = match i64::try_from(ages.len()) {
        Ok(count) if count > 0 => json!(ages.iter().sum::<i64>() / count),
        _ => Value::Null,
    };
    let new_clients = new_clients(firm_id, period).await?;
    let open_count = i64::try_from(open.len()).unwrap_or(i64::MAX);
    let contract_count = i64::try_from(contracts).unwrap_or(i64::MAX);

    Ok(TabReport {
        metrics: vec![
            Metric {
                label: "Processos abertos",
                format: "int",
                value: json!(open_count),
            },
            Metric {
                label: "Novos clientes no período",
                format: "int",
                value: json!(new_clients),
            },
            Metric {
                label: "Contratos ativos",
                format: "int",
                value: json!(contract_count),
            },
            Metric {
                label: "Idade média (dias)",
                format: "days",
                value: average_age,
            },
        ],
        columns: vec![
            Column {
                label: "Indicador",
                format: "text",
            },
            Column {
                label: "Valor",
                format: "int",
            },
        ],
        rows: vec![
            vec![json!("Processos abertos (ativos e suspensos)"), json!(open_count)],
            vec![json!("Novos clientes no período"), json!(new_clients)],
            vec![
                json!("Contratos ativos (processos abertos com honorários contratados)"),
                json!(contract_count),
            ],
        ],
    })
}

async fn new_clients(firm_id: i64, period: &Period) -> laravel::Result<i64> {
    let from = period.from;
    let until = period.until;
    Ok(query!(
        "SELECT count(*)::bigint FROM contacts
         WHERE firm_id = {firm_id} AND contact_type = 'client'
           AND created_at >= ({from}::date::timestamp AT TIME ZONE 'America/Sao_Paulo')
           AND created_at < ({until}::date::timestamp AT TIME ZONE 'America/Sao_Paulo')"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0))
}

async fn tasks(
    user_id: i64,
    firm_id: i64,
    period: &Period,
    responsible: Option<i64>,
    today: Date,
) -> laravel::Result<TabReport> {
    let visible = Task::query()
        .filter(
            Task::firm_id.eq(firm_id)
                & (Task::legal_case_id.is_null() | Task::legal_case_id.is_in(LegalCase::visible_ids(user_id, firm_id))),
        )
        .get()
        .await?;
    let names: BTreeMap<i64, String> = members(firm_id).await?.into_iter().collect();

    let mut per_member: BTreeMap<Option<i64>, [i64; 3]> = BTreeMap::new();
    for task in visible
        .iter()
        .filter(|task| responsible.is_none_or(|id| task.assignee_id == Some(id)))
    {
        let counts = per_member.entry(task.assignee_id).or_insert([0; 3]);
        let open = task.status != "done";
        if open {
            counts[0] += 1;
            if task.due_on.is_some_and(|due| due < today) {
                counts[1] += 1;
            }
        } else if task
            .completed_at
            .and_then(|at| sao_paulo_date(at).ok())
            .is_some_and(|day| day >= period.from && day < period.until)
        {
            counts[2] += 1;
        }
    }
    let totals = per_member.values().fold([0i64; 3], |mut acc, counts| {
        for (slot, value) in acc.iter_mut().zip(counts) {
            *slot += value;
        }
        acc
    });
    let rows = per_member
        .iter()
        .map(|(assignee, counts)| {
            let label = assignee
                .and_then(|id| names.get(&id).cloned())
                .unwrap_or_else(|| "Sem responsável".to_owned());
            vec![json!(label), json!(counts[0]), json!(counts[1]), json!(counts[2])]
        })
        .collect();

    Ok(TabReport {
        metrics: vec![
            Metric {
                label: "Tarefas abertas",
                format: "int",
                value: json!(totals[0]),
            },
            Metric {
                label: "Tarefas atrasadas",
                format: "int",
                value: json!(totals[1]),
            },
            Metric {
                label: "Concluídas no período",
                format: "int",
                value: json!(totals[2]),
            },
        ],
        columns: vec![
            Column {
                label: "Responsável",
                format: "text",
            },
            Column {
                label: "Abertas",
                format: "int",
            },
            Column {
                label: "Atrasadas",
                format: "int",
            },
            Column {
                label: "Concluídas no período",
                format: "int",
            },
        ],
        rows,
    })
}

#[derive(db::FromRow)]
struct FinanceRow {
    status: String,
    amount_cents: i64,
    paid_cents: i64,
    days_overdue: i32,
    issued_on: Date,
    legal_case_id: Option<i64>,
}

async fn finance(user_id: i64, firm_id: i64, period: &Period) -> laravel::Result<TabReport> {
    let rows = query!(
        "SELECT t.status, t.amount_cents,
                COALESCE(sum(s.principal_cents) FILTER (WHERE s.reversed_by_entry_id IS NULL), 0)::bigint AS paid_cents,
                GREATEST(((now() AT TIME ZONE 'America/Sao_Paulo')::date - t.due_on), 0)::int AS days_overdue,
                t.issued_on, l.legal_case_id
         FROM finance_titles t
         LEFT JOIN finance_title_links l ON l.firm_id = t.firm_id AND l.title_id = t.id
         LEFT JOIN finance_title_settlements s ON s.firm_id = t.firm_id AND s.title_id = t.id
         WHERE t.firm_id = {firm_id} AND t.kind = 'receber' AND t.status <> 'cancelado'
         GROUP BY t.id, l.legal_case_id"
    )
    .select_as::<FinanceRow>()
    .await?;
    let visible: HashSet<i64> = visible_cases(user_id, firm_id)
        .await?
        .into_iter()
        .map(|case| case.id)
        .collect();

    // Buckets: a vencer, then overdue by days. Each holds (titles, outstanding cents).
    const BUCKETS: [&str; 5] = [
        "A vencer",
        "1 a 30 dias",
        "31 a 60 dias",
        "61 a 90 dias",
        "Mais de 90 dias",
    ];
    let mut buckets = [(0i64, 0i64); 5];
    let (mut billed, mut received) = (0i64, 0i64);
    for row in rows.iter().filter(|row| {
        row.legal_case_id.is_none_or(|id| visible.contains(&id))
            && row.issued_on >= period.from
            && row.issued_on < period.until
    }) {
        billed += row.amount_cents;
        received += row.paid_cents;
        let outstanding = (row.amount_cents - row.paid_cents).max(0);
        if row.status == "quitado" || outstanding == 0 {
            continue;
        }
        let index = match row.days_overdue {
            0 => 0,
            1..=30 => 1,
            31..=60 => 2,
            61..=90 => 3,
            _ => 4,
        };
        buckets[index].0 += 1;
        buckets[index].1 += outstanding;
    }
    let overdue: i64 = buckets[1..].iter().map(|(_, cents)| cents).sum();
    let open_total: i64 = buckets.iter().map(|(_, cents)| cents).sum();
    let table = BUCKETS
        .iter()
        .zip(buckets.iter())
        .map(|(label, (count, cents))| vec![json!(label), json!(count), json!(cents)])
        .collect();

    Ok(TabReport {
        metrics: vec![
            Metric {
                label: "Faturado no período",
                format: "brl",
                value: json!(billed),
            },
            Metric {
                label: "Recebido no período",
                format: "brl",
                value: json!(received),
            },
            Metric {
                label: "Em aberto",
                format: "brl",
                value: json!(open_total),
            },
            Metric {
                label: "Vencido",
                format: "brl",
                value: json!(overdue),
            },
        ],
        columns: vec![
            Column {
                label: "Faixa de atraso",
                format: "text",
            },
            Column {
                label: "Títulos",
                format: "int",
            },
            Column {
                label: "Valor em aberto (centavos)",
                format: "brl",
            },
        ],
        rows: table,
    })
}

async fn conversion(firm_id: i64, period: &Period) -> laravel::Result<TabReport> {
    let summary = crm_reports::summary(firm_id, &period.filters).await?;
    let totals = &summary.totals;
    let rows = summary
        .by_month
        .iter()
        .map(|row| {
            vec![
                json!(row.month),
                json!(row.created),
                json!(row.won),
                json!(row.lost),
                json!(crm_reports::conversion_bp(row.won, row.lost)),
            ]
        })
        .collect();
    Ok(TabReport {
        metrics: vec![
            Metric {
                label: "Leads criados",
                format: "int",
                value: json!(totals.created),
            },
            Metric {
                label: "Ganhos",
                format: "int",
                value: json!(totals.won),
            },
            Metric {
                label: "Perdidos",
                format: "int",
                value: json!(totals.lost),
            },
            Metric {
                label: "Conversão",
                format: "pct_bp",
                value: json!(totals.conversion_bp),
            },
        ],
        columns: vec![
            Column {
                label: "Mês",
                format: "text",
            },
            Column {
                label: "Criados",
                format: "int",
            },
            Column {
                label: "Ganhos",
                format: "int",
            },
            Column {
                label: "Perdidos",
                format: "int",
            },
            Column {
                label: "Conversão",
                format: "pct_bp",
            },
        ],
        rows,
    })
}

async fn losses(firm_id: i64, period: &Period) -> laravel::Result<TabReport> {
    let summary = crm_reports::summary(firm_id, &period.filters).await?;
    let rows = summary
        .by_loss_reason
        .iter()
        .map(|row| vec![json!(row.loss_reason), json!(row.count)])
        .collect();
    Ok(TabReport {
        metrics: vec![Metric {
            label: "Perdidos",
            format: "int",
            value: json!(summary.totals.lost),
        }],
        columns: vec![
            Column {
                label: "Motivo da perda",
                format: "text",
            },
            Column {
                label: "Oportunidades",
                format: "int",
            },
        ],
        rows,
    })
}

/// Taxa de êxito (#71): the jurimetrics aggregation by practice area, over cases whose outcome date is in the period.
/// Visible cases only and small groups dropped, exactly as on the jurimetrics page.
async fn success_rate(
    user_id: i64,
    firm_id: i64,
    period: &Period,
    responsible: Option<i64>,
) -> laravel::Result<TabReport> {
    let facts = jurimetrics::filter(
        jurimetrics::load_facts(user_id, firm_id).await?,
        period.from,
        period.until,
        responsible,
    );
    let names: BTreeMap<i64, String> = members(firm_id).await?.into_iter().collect();
    let overview = jurimetrics::overview(&facts, &names.into_iter().collect());
    let total = overview.total.as_ref();
    let metric = |label: &'static str, format: &'static str, value: Option<i64>| Metric {
        label,
        format,
        value: value.map_or(Value::Null, |number| json!(number)),
    };
    let rows = overview
        .dimensions
        .iter()
        .find(|table| table.key == "area")
        .map(|table| {
            table
                .groups
                .iter()
                .map(|group| {
                    let summary = &group.summary;
                    vec![
                        json!(group.label),
                        json!(summary.n),
                        json!(summary.success_bp),
                        json!(summary.success_low_bp),
                        json!(summary.success_high_bp),
                        json!(summary.settlement_bp),
                        json!(summary.average_days),
                    ]
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(TabReport {
        metrics: vec![
            metric("Desfechos registrados", "int", total.map(|summary| summary.n)),
            metric("Taxa de êxito", "pct_bp", total.and_then(|summary| summary.success_bp)),
            metric(
                "Taxa de acordo",
                "pct_bp",
                total.and_then(|summary| summary.settlement_bp),
            ),
            metric(
                "Duração média (dias)",
                "days",
                total.and_then(|summary| summary.average_days),
            ),
        ],
        columns: vec![
            Column {
                label: "Área de atuação",
                format: "text",
            },
            Column {
                label: "Processos",
                format: "int",
            },
            Column {
                label: "Êxito",
                format: "pct_bp",
            },
            Column {
                label: "Êxito (IC 95% inferior)",
                format: "pct_bp",
            },
            Column {
                label: "Êxito (IC 95% superior)",
                format: "pct_bp",
            },
            Column {
                label: "Acordos",
                format: "pct_bp",
            },
            Column {
                label: "Duração média (dias)",
                format: "days",
            },
        ],
        rows,
    })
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

use std::collections::BTreeMap;

use laravel::db::query;
use laravel::time::civil::Date;
use serde_json::{Value, json};

use super::{Column, Metric, Period, TabReport, age_in_days, members};
use crate::models::{LegalCase, Task};
use crate::services::follow_ups::sao_paulo_date;

/// The firm's cases this user may see. Everything case-linked goes through this set.
pub(super) async fn visible_cases(user_id: i64, firm_id: i64) -> laravel::Result<Vec<LegalCase>> {
    LegalCase::query()
        .filter(LegalCase::visible_to(user_id, firm_id))
        .get()
        .await
}

pub(super) async fn kpis(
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
    let average_age = average_open_age(&open, today);
    let new_clients = new_clients(firm_id, period).await?;
    let open_count = i64::try_from(open.len()).unwrap_or(i64::MAX);
    let contract_count = i64::try_from(contracts).unwrap_or(i64::MAX);
    Ok(kpi_report(open_count, contract_count, new_clients, average_age))
}

/// Average age in days of the open cases with an opening date, or null when there are none.
fn average_open_age(open: &[&LegalCase], today: Date) -> Value {
    let ages: Vec<i64> = open
        .iter()
        .filter_map(|case| case.opened_on)
        .map(|opened| age_in_days(opened, today))
        .collect();
    match i64::try_from(ages.len()) {
        Ok(count) if count > 0 => json!(ages.iter().sum::<i64>() / count),
        _ => Value::Null,
    }
}

fn kpi_report(open_count: i64, contract_count: i64, new_clients: i64, average_age: Value) -> TabReport {
    TabReport {
        metrics: kpi_metrics(open_count, contract_count, new_clients, average_age),
        columns: kpi_columns(),
        rows: vec![
            vec![json!("Processos abertos (ativos e suspensos)"), json!(open_count)],
            vec![json!("Novos clientes no período"), json!(new_clients)],
            vec![
                json!("Contratos ativos (processos abertos com honorários contratados)"),
                json!(contract_count),
            ],
        ],
    }
}

fn kpi_metrics(open_count: i64, contract_count: i64, new_clients: i64, average_age: Value) -> Vec<Metric> {
    vec![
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
    ]
}

fn kpi_columns() -> Vec<Column> {
    vec![
        Column {
            label: "Indicador",
            format: "text",
        },
        Column {
            label: "Valor",
            format: "int",
        },
    ]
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

pub(super) async fn tasks(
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
    let per_member = count_member_tasks(&visible, responsible, today, period);
    let totals = per_member.values().fold([0i64; 3], |mut acc, counts| {
        for (slot, value) in acc.iter_mut().zip(counts) {
            *slot += value;
        }
        acc
    });
    Ok(TabReport {
        metrics: task_metrics(&totals),
        columns: task_columns(),
        rows: task_rows(&per_member, &names),
    })
}

/// Per assignee: `[open, overdue, completed in the period]`.
fn count_member_tasks(
    visible: &[Task],
    responsible: Option<i64>,
    today: Date,
    period: &Period,
) -> BTreeMap<Option<i64>, [i64; 3]> {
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
    per_member
}

fn task_metrics(totals: &[i64; 3]) -> Vec<Metric> {
    vec![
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
    ]
}

fn task_rows(per_member: &BTreeMap<Option<i64>, [i64; 3]>, names: &BTreeMap<i64, String>) -> Vec<Vec<Value>> {
    per_member
        .iter()
        .map(|(assignee, counts)| {
            let label = assignee
                .and_then(|id| names.get(&id).cloned())
                .unwrap_or_else(|| "Sem responsável".to_owned());
            vec![json!(label), json!(counts[0]), json!(counts[1]), json!(counts[2])]
        })
        .collect()
}

fn task_columns() -> Vec<Column> {
    vec![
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
    ]
}

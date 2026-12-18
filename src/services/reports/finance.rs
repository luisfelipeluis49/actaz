use std::collections::HashSet;

use laravel::db::{self, query};
use laravel::time::civil::Date;
use serde_json::json;

use super::operational::visible_cases;
use super::{Column, Metric, Period, TabReport};

#[derive(db::FromRow)]
struct FinanceRow {
    status: String,
    amount_cents: i64,
    paid_cents: i64,
    days_overdue: i32,
    issued_on: Date,
    legal_case_id: Option<i64>,
}

pub(super) async fn finance(user_id: i64, firm_id: i64, period: &Period) -> laravel::Result<TabReport> {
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

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::{Column, Metric, Period, TabReport, members};
use crate::services::crm_reports::{self, Summary};
use crate::services::jurimetrics::{self, Overview};

pub(super) async fn conversion(firm_id: i64, period: &Period) -> laravel::Result<TabReport> {
    let summary = crm_reports::summary(firm_id, &period.filters).await?;
    Ok(TabReport {
        metrics: conversion_metrics(&summary),
        columns: conversion_columns(),
        rows: conversion_rows(&summary),
    })
}

fn conversion_metrics(summary: &Summary) -> Vec<Metric> {
    let totals = &summary.totals;
    vec![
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
    ]
}

fn conversion_rows(summary: &Summary) -> Vec<Vec<Value>> {
    summary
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
        .collect()
}

fn conversion_columns() -> Vec<Column> {
    vec![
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
    ]
}

pub(super) async fn losses(firm_id: i64, period: &Period) -> laravel::Result<TabReport> {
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
pub(super) async fn success_rate(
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
        None,
    );
    let names: BTreeMap<i64, String> = members(firm_id).await?.into_iter().collect();
    let overview = jurimetrics::overview(&facts, &names.into_iter().collect());
    Ok(TabReport {
        metrics: success_metrics(&overview),
        columns: success_columns(),
        rows: area_success_rows(&overview),
    })
}

fn optional_metric(label: &'static str, format: &'static str, value: Option<i64>) -> Metric {
    Metric {
        label,
        format,
        value: value.map_or(Value::Null, |number| json!(number)),
    }
}

fn success_metrics(overview: &Overview) -> Vec<Metric> {
    let total = overview.total.as_ref();
    vec![
        optional_metric("Desfechos registrados", "int", total.map(|summary| summary.n)),
        optional_metric("Taxa de êxito", "pct_bp", total.and_then(|summary| summary.success_bp)),
        optional_metric(
            "Taxa de acordo",
            "pct_bp",
            total.and_then(|summary| summary.settlement_bp),
        ),
        optional_metric(
            "Duração média (dias)",
            "days",
            total.and_then(|summary| summary.average_days),
        ),
    ]
}

fn area_success_rows(overview: &Overview) -> Vec<Vec<Value>> {
    overview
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
                .collect::<Vec<Vec<Value>>>()
        })
        .unwrap_or_default()
}

fn success_columns() -> Vec<Column> {
    vec![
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
    ]
}

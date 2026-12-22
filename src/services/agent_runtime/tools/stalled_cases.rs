//! Processos parados: the open stagnation alerts, as the daily job stored them.

use crate::http::handlers::law::stagnation_alerts::visible_alerts;
use crate::models::stagnation_alert::STATUS_OPEN;
use crate::models::{StagnationAlert, StagnationAlertPolicy};
use crate::services::agent_runtime::case_context::{open_case_ids, visible_case_titles};

use super::*;

const LIMIT: i64 = 10;

/// What each kind of alert says, in the words of the Processos parados page (`i18n/stagnation.ts`).
const KIND_LABELS: [(&str, &str); 5] = [
    ("threshold", "Limite do escritório"),
    ("cpc_485_ii", "Paralisação (art. 485, II, CPC)"),
    ("cpc_485_iii", "Abandono pelo autor (art. 485, III, CPC)"),
    (
        "enforcement_suspension",
        "Suspensão da execução (art. 921, CPC; art. 40, Lei 6.830/1980)",
    ),
    (
        "intercurrent_prescription",
        "Prescrição intercorrente (art. 921, § 4º, CPC; art. 40, § 4º, Lei 6.830/1980)",
    ),
];

pub(super) const TOOLS: &[ToolSpec] = &[ToolSpec {
    name: "listar_processos_parados",
    title: "Procurando processos parados",
    description: "Lista os alertas em aberto de processos sem movimentação, dos parados há mais tempo para os mais \
                  recentes, com a data da última movimentação e o motivo do alerta.",
    input_schema: stalled_schema,
    effect: ToolEffect::Read,
    permission: Some("law.cases.view"),
    module: "processos_parados",
    run: |ctx, args| Box::pin(stalled_cases(ctx, args)),
}];

fn stalled_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "limit": { "type": "integer", "description": "Máximo de alertas, de 1 a 10" }
        }
    })
}

async fn stalled_cases(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    if !StagnationAlertPolicy::view_any(ctx.user, ctx.firm_id).await {
        return Err(denied_output("Permissão law.cases.view necessária para consultar processos parados.").into());
    }
    let limit = limit_arg(args, LIMIT, LIMIT).unsigned_abs();
    let open_alerts = visible_alerts(ctx.user.id, ctx.firm_id).filter(StagnationAlert::status.eq(STATUS_OPEN));
    let in_open_cases = StagnationAlert::legal_case_id.is_in(open_case_ids(ctx.user, ctx.firm_id));
    let listed = open_alerts.clone().filter(in_open_cases);
    let total = listed.clone().count().await?;
    let restricted = if ctx.unsealed_only {
        0
    } else {
        open_alerts.count().await?.saturating_sub(total)
    };
    let alerts = listed
        .order_by(StagnationAlert::days_without_movement.desc())
        .order_by(StagnationAlert::id.desc())
        .limit(limit)
        .get()
        .await?;

    let mut output = listed_alerts(ctx, &alerts).await?;
    output.result = json!({
        "total": total,
        "alerts": output.result,
        "restricted_count": restricted,
        "note": "legal_date é a data legal que o sistema calculou para o alerta: repita-a como está. restricted_count \
                 são alertas de processos restritos, que devem ser consultados na página Processos parados.",
    });
    Ok(output)
}

/// The alerts themselves, each citing its case.
async fn listed_alerts(ctx: &ToolContext<'_>, alerts: &[StagnationAlert]) -> laravel::Result<ToolExecutionOutput> {
    let case_ids: Vec<i64> = alerts.iter().map(|alert| alert.legal_case_id).collect();
    let titles = visible_case_titles(ctx.user, ctx.firm_id, Some(&case_ids)).await?;
    let mut output = ToolExecutionOutput::bare("ok", Value::Null);
    let mut entries = Vec::with_capacity(alerts.len());
    for alert in alerts {
        // Listed alerts are of open cases only, so each has a title.
        let Some(Some(title)) = titles.get(&alert.legal_case_id) else {
            continue;
        };
        entries.push(alert_entry(alert, title, ctx.user.id));
        output.citations.push(cases::citation_of(alert.legal_case_id, title));
        output.touched_case_ids.push(alert.legal_case_id);
    }
    output.result = Value::Array(entries);
    Ok(output)
}

fn alert_entry(alert: &StagnationAlert, case_title: &str, user_id: i64) -> Value {
    let label = KIND_LABELS.iter().find(|(kind, _)| *kind == alert.kind);
    json!({
        "source_ref": format!("processo:{}", alert.legal_case_id),
        "legal_case_id": alert.legal_case_id,
        "case_title": case_title,
        "reason": label.map_or(alert.kind.as_str(), |(_, label)| label),
        "last_movement_on": alert.last_movement_on.to_string(),
        "days_without_movement": alert.days_without_movement,
        "threshold_days": alert.threshold_days,
        "legal_date": alert.legal_date.map(|date| date.to_string()),
        "assigned_to_user": alert.responsible_user_id == Some(user_id),
    })
}

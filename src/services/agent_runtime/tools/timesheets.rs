//! Horas: the user's own logged hours, and new ones by proposal.

use laravel::time::ToSpan;
use laravel::time::civil::Date;

use crate::http::handlers::agenda::{TIMEZONE, local_today};
use crate::http::handlers::erp::timesheets::{can_access_entries, minutes_by_day, minutes_by_day_unsealed};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::agent_runtime::PROPOSAL_KIND_LOG_TIME_ENTRY;
use crate::services::agent_runtime::clock::{long_date_pt, weekday_pt};
use crate::services::agent_runtime::proposals::LogTimeEntryProposalPayload;
use crate::services::timesheets::format_hours;

use super::propose::{PreparedProposal, Proposing, payload_json};
use super::*;

const DEFAULT_DAYS: i64 = 7;
const MAX_DAYS: i64 = 90;

pub(super) const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "resumo_horas",
        title: "Consultando as horas lançadas",
        description: "Soma, por dia, as horas que o próprio usuário já lançou em um período de até 90 dias (padrão: os \
                      últimos 7 dias).",
        input_schema: totals_schema,
        effect: ToolEffect::Read,
        permission: Some("timesheet.log"),
        module: "horas",
        run: |ctx, args| Box::pin(logged_hours(ctx, args)),
    },
    ToolSpec {
        name: "propose_time_entry",
        title: "Preparando um lançamento de horas para aprovação",
        description: "Propõe lançar horas trabalhadas em um processo na folha de horas do usuário (requer aprovação \
                      humana). O lançamento fica como rascunho, para o usuário enviar depois.",
        input_schema: entry_schema,
        effect: ToolEffect::Propose,
        permission: Some("timesheet.log"),
        module: "horas",
        run: |ctx, args| Box::pin(propose_entry(ctx, args)),
    },
];

fn totals_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "from": { "type": "string", "description": "Primeiro dia (AAAA-MM-DD); padrão: 6 dias antes do último" },
            "to": { "type": "string", "description": "Último dia (AAAA-MM-DD); padrão: hoje" }
        }
    })
}

/// Minutes only: neither the activity nor the case of an entry leaves here, so hours on sealed cases may count.
async fn logged_hours(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    if !can_access_entries(ctx.user, ctx.firm_id).await? {
        return Err(denied_output("Permissão timesheet.log necessária para consultar as horas.").into());
    }
    let to = date_arg(args, "to")?.map_or_else(local_today, Ok)?;
    let from = date_arg(args, "from")?.unwrap_or(to.saturating_sub((DEFAULT_DAYS - 1).days()));
    check_period(from, to, MAX_DAYS)?;
    let member = FirmContext::resolve_in_firm(ctx.user, ctx.firm_id).await?.membership;
    let mut days = if ctx.unsealed_only {
        minutes_by_day_unsealed(&member, from, to).await?
    } else {
        minutes_by_day(&member, from, to).await?
    };
    days.sort_unstable();

    let source = "horas:0";
    let total: i64 = days.iter().map(|(_, minutes)| minutes).sum();
    let result = json!({
        "source_ref": source,
        "from": from.to_string(),
        "to": to.to_string(),
        "total": format_hours(total),
        "days": days.iter().map(day_entry).collect::<Vec<_>>(),
        "note": "Horas no formato H:MM. Dias sem lançamento não aparecem.",
    });
    let citation = ToolCitation::internal(
        source.to_string(),
        "horas",
        0,
        "Horas lançadas".to_string(),
        "/erp/horas".to_string(),
    );
    Ok(ToolExecutionOutput::cited(result, vec![citation]))
}

fn day_entry((day, minutes): &(Date, i64)) -> Value {
    json!({ "date": day.to_string(), "weekday": weekday_pt(*day), "hours": format_hours(*minutes) })
}

fn entry_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "legal_case_id": { "type": "integer", "description": "ID do processo no ERP" },
            "date": { "type": "string", "description": "Dia trabalhado (AAAA-MM-DD); padrão: hoje" },
            "minutes": { "type": "integer", "description": "Duração em minutos, de 1 a 1440" },
            "description": { "type": "string", "description": "Atividade realizada, até 500 caracteres" },
            "billable": { "type": "boolean", "description": "Se a atividade é faturável; padrão: true" }
        },
        "required": ["legal_case_id", "minutes", "description"]
    })
}

async fn propose_entry(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    let case_id = ctx.case_id(args);
    let Proposing { run, case } = propose::proposing_run(ctx, case_id).await?;
    let case_id = case_id.ok_or_else(|| error_output("Informe legal_case_id para lançar horas."))?;
    let worked_on = worked_on(&run, args)?;
    let payload = LogTimeEntryProposalPayload {
        legal_case_id: case_id,
        worked_on: worked_on.to_string(),
        minutes: int_arg(args, "minutes").ok_or_else(|| error_output("Informe a duração em minutos (minutes)."))?,
        description: plain_arg(args, "description")
            .ok_or_else(|| error_output("Informe a atividade realizada (description)."))?,
        billable: bool_arg(args, "billable", true),
    };
    let checked = payload.checked_entry(ctx.user, ctx.firm_id).await;
    checked.map_err(propose::refusal)?;

    let day = long_date_pt(worked_on);
    let billable = if payload.billable {
        "faturável"
    } else {
        "não faturável"
    };
    let prepared = PreparedProposal {
        case_id: Some(case_id),
        contact_id: None,
        kind: PROPOSAL_KIND_LOG_TIME_ENTRY,
        summary: format!(
            "Lançar {} h ({billable}) em {day}: {}{}",
            format_hours(payload.minutes),
            payload.description,
            propose::about(None, case.as_deref()),
        ),
        payload_json: payload_json(&payload),
        title: format!("Horas em {day}"),
        echo_case_id: true,
    };
    propose::record(ctx, &run, prepared).await
}

/// The day worked. Without one it is the day of the request: the same request then always gives the same proposal.
fn worked_on(run: &AgentRun, args: &Value) -> Result<Date, ToolStop> {
    match date_arg(args, "date")? {
        Some(date) => Ok(date),
        None => Ok(run.created_at.in_tz(TIMEZONE).map_err(laravel::Error::from)?.date()),
    }
}

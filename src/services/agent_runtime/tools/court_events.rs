//! Audiências & Perícias: the hearings and expert examinations of the whole firm.

use crate::http::handlers::agenda::AgendaScope;
use crate::http::handlers::agenda::court::collect_court_events;
use crate::models::HearingPolicy;
use crate::services::agent_runtime::case_context::visible_case_titles;

use super::agenda::{agenda_output, agenda_scope};
use super::*;

const DEFAULT_DAYS: i64 = 30;
const MAX_DAYS: i64 = 90;

pub(super) const TOOLS: &[ToolSpec] = &[ToolSpec {
    name: "listar_audiencias",
    title: "Consultando audiências e perícias",
    description: "Lista as audiências e perícias dos processos visíveis ao usuário em um período de até 90 dias, sob a \
                  responsabilidade de qualquer pessoa do escritório. Pode ser limitada a um processo ou às do próprio \
                  usuário.",
    input_schema: court_events_schema,
    effect: ToolEffect::Read,
    permission: Some("law.cases.view"),
    module: "audiencias",
    run: |ctx, args| Box::pin(court_events(ctx, args)),
}];

fn court_events_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "from": { "type": "string", "description": "Primeiro dia (AAAA-MM-DD); padrão: hoje" },
            "to": { "type": "string", "description": "Último dia (AAAA-MM-DD); padrão: 30 dias depois, no máximo 90" },
            "legal_case_id": { "type": "integer", "description": "Só as deste processo (opcional)" },
            "only_mine": { "type": "boolean", "description": "true para só as do próprio usuário; padrão: false" }
        }
    })
}

async fn court_events(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    if !HearingPolicy::view_any(ctx.user, ctx.firm_id).await {
        return Err(denied_output("Permissão law.cases.view necessária para consultar audiências e perícias.").into());
    }
    let period = period_arg(args, DEFAULT_DAYS, MAX_DAYS)?;
    let legal_case_id = int_arg(args, "legal_case_id");
    if let Some(case_id) = legal_case_id {
        cases::open_case(ctx, case_id).await?;
    }
    let titles = visible_case_titles(ctx.user, ctx.firm_id, None).await?;
    let scope = AgendaScope {
        assignee_id: bool_arg(args, "only_mine", false).then_some(ctx.user.id),
        legal_case_id,
        ..agenda_scope(ctx, &titles).await
    };
    let items = collect_court_events(&scope, period.0, period.1).await?;
    Ok(agenda_output(
        items,
        &titles,
        period,
        "Audiências & Perícias",
        ctx.unsealed_only,
    ))
}

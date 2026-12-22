//! Funil and Follow-ups: the CRM board in numbers, and whom to get back to.

use crate::http::handlers::erp::follow_ups;
use crate::http::handlers::erp::funnel::{BOARD, RECENT_OUTCOME_DAYS, StageTotals, stage_totals};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::follow_up::{FollowUpPolicy, STATUS_DUE};
use crate::models::opportunity::OpportunityPolicy;

use super::*;

const FOLLOW_UP_LIMIT: i64 = 20;
const STAGE_KINDS: &[&str] = &["open", "won", "lost"];
const NO_PERMISSION: &str = "Permissão crm.contacts.view necessária para consultar o CRM.";

pub(super) const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "resumo_funil",
        title: "Consultando o funil do CRM",
        description: "Conta as oportunidades em cada etapa do funil do CRM e quantas têm follow-up vencido. Não traz \
                      nomes.",
        input_schema: funnel_schema,
        effect: ToolEffect::Read,
        permission: Some("crm.contacts.view"),
        module: "funil",
        run: |ctx, args| Box::pin(funnel_summary(ctx, args)),
    },
    ToolSpec {
        name: "listar_follow_ups",
        title: "Consultando os follow-ups",
        description: "Lista os follow-ups em aberto do CRM (retornos a contatos), começando pelos que já deveriam ter \
                      sido feitos. Um administrador vê os do escritório; os demais, os seus.",
        input_schema: follow_ups_schema,
        effect: ToolEffect::Read,
        permission: Some("crm.contacts.view"),
        module: "follow_ups",
        run: |ctx, args| Box::pin(open_follow_ups(ctx, args)),
    },
];

fn funnel_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "kind": {
                "type": "string",
                "enum": STAGE_KINDS,
                "description": "Só as etapas em andamento (open), ganhas (won) ou perdidas (lost); omita para todas"
            }
        }
    })
}

fn follow_ups_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "limit": { "type": "integer", "description": "Máximo de follow-ups, de 1 a 20" }
        }
    })
}

async fn funnel_summary(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    if !OpportunityPolicy::view_any(ctx.user, ctx.firm_id).await {
        return Err(denied_output(NO_PERMISSION).into());
    }
    let kind = choice_arg(
        args,
        "kind",
        STAGE_KINDS,
        "Tipo de etapa inválido. Use open, won ou lost.",
    )?;
    let totals = stage_totals(ctx.firm_id).await?;
    let stages: Vec<Value> = totals
        .iter()
        .filter(|stage| kind.as_ref().is_none_or(|kind| stage.kind == *kind))
        .map(stage_entry)
        .collect();
    let source = "funil:0";
    let result = json!({
        "source_ref": source,
        "stages": stages,
        "note": format!(
            "kind: open (em andamento), won (ganha) ou lost (perdida). As etapas won e lost contam só os últimos \
             {RECENT_OUTCOME_DAYS} dias."
        ),
    });
    let citation = ToolCitation::internal(
        source.to_string(),
        "funil",
        0,
        "Funil do CRM".to_string(),
        BOARD.to_string(),
    );
    Ok(ToolExecutionOutput::cited(result, vec![citation]))
}

fn stage_entry(stage: &StageTotals) -> Value {
    json!({
        "stage": stage.name,
        "kind": stage.kind,
        "opportunities": stage.cards,
        "with_follow_up_due": stage.follow_ups_due,
    })
}

async fn open_follow_ups(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    if !FollowUpPolicy::view_any(ctx.user, ctx.firm_id).await {
        return Err(denied_output(NO_PERMISSION).into());
    }
    let limit = limit_arg(args, FOLLOW_UP_LIMIT, FOLLOW_UP_LIMIT) as usize;
    let firm = FirmContext::resolve_in_firm(ctx.user, ctx.firm_id).await?;
    let rows = follow_ups::open_for(ctx.user, &firm).await?;

    let listed = &rows[..rows.len().min(limit)];
    let mut output = ToolExecutionOutput::bare("ok", Value::Null);
    output.citations = listed
        .iter()
        .map(|row| crm::contact_citation(row.contact_id, &row.contact_name))
        .collect();
    output.touched_sources = listed.iter().map(|row| crm::contact_source(row.contact_id)).collect();
    output.result = json!({
        "total": rows.len(),
        "due_count": rows.iter().filter(|row| row.status == STATUS_DUE).count(),
        "follow_ups": listed.iter().map(follow_up_entry).collect::<Vec<_>>(),
        "note": "due diz se o dia do follow-up já chegou. sequence é a ordem do retorno ao contato: 1º, 2º ou 3º.",
    });
    Ok(output)
}

fn follow_up_entry(row: &follow_ups::Row) -> Value {
    json!({
        "source_ref": format!("contato:{}", row.contact_id),
        "contact": { "id": row.contact_id, "name": row.contact_name },
        "due_on": row.due_on.to_string(),
        "due": row.status == STATUS_DUE,
        "sequence": row.sequence,
    })
}

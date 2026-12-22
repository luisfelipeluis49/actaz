//! Memória do escritório: new entries, by proposal.

use crate::models::agent_runtime::PROPOSAL_KIND_PROPOSE_MEMORY;
use crate::models::firm_memory::{SCOPE_FIRM, SCOPE_PERSONAL};
use crate::services::agent_runtime::proposals::ProposeMemoryProposalPayload;

use super::propose::{PreparedProposal, payload_json};
use super::*;

pub(super) const TOOLS: &[ToolSpec] = &[ToolSpec {
    name: "propose_firm_memory",
    title: "Preparando uma anotação para a memória do escritório",
    description: "Propõe uma nova entrada na Memória do Escritório (requer aprovação humana).",
    input_schema: schema,
    effect: ToolEffect::Propose,
    permission: Some("law.memory.manage"),
    module: "memoria",
    run: |ctx, args| Box::pin(propose_memory(ctx, args)),
}];

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "title": { "type": "string", "description": "Título da entrada (até 160 caracteres)" },
            "content": { "type": "string", "description": "Conteúdo da entrada (até 4000 caracteres)" },
            "scope": { "type": "string", "enum": [SCOPE_FIRM, SCOPE_PERSONAL] },
            "legal_case_id": { "type": "integer", "description": "ID opcional do processo relacionado" }
        },
        "required": ["title", "content"]
    })
}

async fn propose_memory(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    let case_id = ctx.case_id(args);
    let run = propose::proposing_run(ctx, case_id).await?.run;
    let title = plain_arg(args, "title").filter(|title| title.len() <= 160);
    let content = plain_arg(args, "content").filter(|content| content.len() <= 4000);
    let (Some(title), Some(content)) = (title, content) else {
        return Err(error_output("Informe título (até 160 caracteres) e conteúdo (até 4000 caracteres).").into());
    };
    let scope = match str_arg(args, "scope").as_deref() {
        Some(SCOPE_PERSONAL) => SCOPE_PERSONAL,
        _ => SCOPE_FIRM,
    };
    let payload = ProposeMemoryProposalPayload {
        title: title.clone(),
        content,
        scope: scope.to_string(),
        legal_case_id: case_id,
    };
    let prepared = PreparedProposal {
        case_id,
        contact_id: None,
        kind: PROPOSAL_KIND_PROPOSE_MEMORY,
        summary: format!("Adicionar à memória do escritório: {title}"),
        payload_json: payload_json(&payload),
        title,
        echo_case_id: false,
    };
    propose::record(ctx, &run, prepared).await
}

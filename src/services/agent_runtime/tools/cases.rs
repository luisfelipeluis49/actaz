//! Processos: searching cases, a case's own record, and the gate every tool about one case goes through.

use std::collections::HashMap;

use crate::http::handlers::law::cases::contact_names;
use crate::models::legal_case::CASE_STATUSES;
use crate::services::agent_runtime::case_context::{self, CaseMatch};

use super::*;

const SEARCH_LIMIT: i64 = 10;

pub(super) const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "get_case_summary",
        title: "Consultando os dados do processo",
        description: "Lê o resumo cadastral de um processo visível ao usuário.",
        input_schema: case_id_schema,
        effect: ToolEffect::Read,
        permission: Some("law.cases.view"),
        module: "processos",
        run: |ctx, args| Box::pin(case_summary(ctx, args)),
    },
    ToolSpec {
        name: "buscar_processos",
        title: "Procurando processos",
        description: "Procura processos visíveis ao usuário por título, número CNJ ou nome do cliente. Use para \
                      descobrir o legal_case_id de um processo citado sem o ID.",
        input_schema: search_schema,
        effect: ToolEffect::Read,
        permission: Some("law.cases.view"),
        module: "processos",
        run: |ctx, args| Box::pin(search(ctx, args)),
    },
];

/// Schema of the tools that only need the case.
pub(super) fn case_id_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "legal_case_id": {
                "type": "integer",
                "description": "ID do processo no ERP"
            }
        },
        "required": ["legal_case_id"]
    })
}

fn search_schema() -> Value {
    let status = json!({
        "type": "string",
        "enum": CASE_STATUSES,
        "description": "Situação do processo (opcional)"
    });
    json!({
        "type": "object",
        "properties": {
            "query": { "type": "string", "description": "Parte do título, número CNJ ou nome do cliente" },
            "status": status,
            "limit": { "type": "integer", "description": "Máximo de resultados, de 1 a 10" }
        },
        "required": ["query"]
    })
}

async fn case_summary(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    let allowed = can_view_cases(ctx.user, ctx.firm_id).await;
    let denial = "Permissão law.cases.view necessária para consultar processos.";
    let open_case = require_open_case(ctx, args, allowed, denial).await?;

    let citation = case_citation(&open_case);
    let result = json!({ "source_ref": citation.ref_key, "case": open_case });
    Ok(ToolExecutionOutput::for_case(result, vec![citation], open_case.id))
}

fn case_citation(open_case: &OpenCase) -> ToolCitation {
    citation_of(open_case.id, &open_case.title)
}

/// The source of something said about an open case.
pub(super) fn citation_of(case_id: i64, title: &str) -> ToolCitation {
    ToolCitation::internal(
        format!("processo:{case_id}"),
        "processo",
        case_id,
        format!("Processo #{case_id}: {title}"),
        format!("/erp/juridico/cases/{case_id}"),
    )
}

/// Appends unique `[processo:ID]` citations for open cases named in a listing tool's output.
pub(super) fn append_case_citations(
    citations: &mut Vec<ToolCitation>,
    case_ids: impl IntoIterator<Item = i64>,
    titles: &HashMap<i64, Option<String>>,
) {
    for case_id in case_ids {
        let Some(Some(title)) = titles.get(&case_id) else {
            continue;
        };
        let key = format!("processo:{case_id}");
        if !citations.iter().any(|c| c.ref_key == key) {
            citations.push(citation_of(case_id, title));
        }
    }
}

async fn search(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    if !can_view_cases(ctx.user, ctx.firm_id).await {
        return Err(denied_output("Permissão law.cases.view necessária para procurar processos.").into());
    }
    let query = required_arg(
        args,
        "query",
        "Informe em query o título, o número CNJ ou o nome do cliente.",
    )?;
    let status = choice_arg(
        args,
        "status",
        CASE_STATUSES,
        "Situação inválida. Use active, suspended, closed ou archived.",
    )?;
    let limit = limit_arg(args, SEARCH_LIMIT, SEARCH_LIMIT).unsigned_abs();
    let matches = if ctx.unsealed_only {
        case_context::search_open_cases(ctx.user, ctx.firm_id, &query, status.as_deref(), limit).await?
    } else {
        case_context::search_cases(ctx.user, ctx.firm_id, &query, status.as_deref(), limit).await?
    };
    let clients = contact_names(ctx.firm_id, matches.iter().filter_map(|found| found.contact_id)).await?;
    Ok(search_output(matches, &clients, ctx.unsealed_only))
}

/// A sealed case comes back as restricted only. It still counts as touched, so the run follows its secrecy.
fn search_output(matches: Vec<CaseMatch>, clients: &HashMap<i64, String>, unsealed_only: bool) -> ToolExecutionOutput {
    let mut output = ToolExecutionOutput::bare("ok", Value::Null);
    let mut found_cases = Vec::with_capacity(matches.len());
    for found in matches {
        match found.access {
            CaseAccess::Open(open_case) => {
                let client = found.contact_id.and_then(|id| Some((id, clients.get(&id)?)));
                found_cases.push(found_case_entry(&open_case, client));
                output.citations.push(case_citation(&open_case));
                append_contact_citation(&mut output.citations, client);
                output.touched_case_ids.push(open_case.id);
                output
                    .touched_sources
                    .extend(client.map(|(id, _)| crm::contact_source(id)));
            }
            CaseAccess::Sealed { id } if !unsealed_only => {
                found_cases.push(restricted_case_entry(id));
                output.touched_case_ids.push(id);
            }
            CaseAccess::Sealed { .. } | CaseAccess::NotFound => {}
        }
    }
    output.result = json!({ "found": found_cases.len(), "cases": found_cases });
    output
}

fn restricted_case_entry(id: i64) -> Value {
    json!({ "id": id, "restricted": true, "message": SEALED_PLACEHOLDER })
}

fn append_contact_citation(citations: &mut Vec<ToolCitation>, client: Option<(i64, &String)>) {
    let Some((id, name)) = client else {
        return;
    };
    let key = format!("contato:{id}");
    if !citations.iter().any(|c| c.ref_key == key) {
        citations.push(crm::contact_citation(id, name));
    }
}

fn found_case_entry(open_case: &OpenCase, client: Option<(i64, &String)>) -> Value {
    json!({
        "source_ref": format!("processo:{}", open_case.id),
        "id": open_case.id,
        "title": open_case.title,
        "case_number": open_case.case_number,
        "status": open_case.status,
        "case_type": open_case.case_type,
        "practice_area": open_case.practice_area,
        "client": client.map(|(id, name)| json!({ "id": id, "name": name })),
    })
}

/// The open case a call is about. Stops when no case is given, with `denial` when the user lacks the module's
/// permission (`allowed`), and for a missing, hidden or sealed case.
pub(super) async fn require_open_case(
    ctx: &ToolContext<'_>,
    args: &Value,
    allowed: bool,
    denial: &str,
) -> Result<Box<OpenCase>, ToolStop> {
    let Some(case_id) = ctx.case_id(args) else {
        return Err(error_output("Informe legal_case_id para consultar o processo.").into());
    };
    if !allowed {
        return Err(denied_output(denial).into());
    }
    open_case(ctx, case_id).await
}

/// The case, or the answer that stops the call: hidden and missing cases look the same, a sealed one is a placeholder.
pub(super) async fn open_case(ctx: &ToolContext<'_>, case_id: i64) -> Result<Box<OpenCase>, ToolStop> {
    match resolve_case(ctx.user, ctx.firm_id, case_id).await? {
        CaseAccess::NotFound => Err(not_found_output("Processo não encontrado.").into()),
        CaseAccess::Sealed { .. } if ctx.unsealed_only => Err(not_found_output("Processo não encontrado.").into()),
        CaseAccess::Sealed { id } => Err(sealed_case_output(id).into()),
        CaseAccess::Open(open_case) => Ok(open_case),
    }
}

fn sealed_case_output(id: i64) -> ToolExecutionOutput {
    ToolExecutionOutput {
        outcome: "sealed_placeholder",
        result: json!({
            "legal_case_id": id,
            "sealed": true,
            "message": SEALED_PLACEHOLDER,
        }),
        citations: vec![ToolCitation::internal(
            format!("processo:{id}"),
            "processo",
            id,
            format!("{SEALED_PLACEHOLDER} (#{id})"),
            format!("/erp/juridico/cases/{id}"),
        )],
        touched_case_ids: vec![id],
        touched_sources: Vec::new(),
    }
}

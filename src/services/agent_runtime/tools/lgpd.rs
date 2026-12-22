//! LGPD: data subjects' requests, without identity data (ADR 0063).

use crate::models::data_subject_request::REQUEST_STATUSES;
use crate::models::{DataSubjectRequest, DataSubjectRequestPolicy};

use super::*;

const DEFAULT_LIMIT: i64 = 5;
const MAX_LIMIT: i64 = 10;

pub(super) const TOOLS: &[ToolSpec] = &[ToolSpec {
    name: "listar_solicitacoes_lgpd",
    title: "Consultando as solicitações LGPD",
    description: "Lista somente leitura de metadados estruturados (não sigilosos) das solicitações LGPD de titulares do escritório.",
    input_schema: requests_schema,
    effect: ToolEffect::Read,
    permission: Some("lgpd.gerir"),
    module: "lgpd",
    run: |ctx, args| Box::pin(requests(ctx, args)),
}];

fn requests_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "request_id": {
                "type": "integer",
                "description": "ID opcional de uma solicitação LGPD específica do escritório"
            },
            "status": {
                "type": "string",
                "enum": REQUEST_STATUSES,
                "description": "Filtro opcional pelo status da solicitação"
            },
            "limit": {
                "type": "integer",
                "minimum": 1,
                "maximum": MAX_LIMIT,
                "description": "Quantidade máxima de solicitações retornadas (padrão 5, máximo 10)"
            }
        }
    })
}

async fn requests(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    if !DataSubjectRequestPolicy::view_any(ctx.user, ctx.firm_id).await {
        return Err(
            denied_output("Permissão lgpd.gerir necessária para consultar solicitações de titulares (LGPD).").into(),
        );
    }
    let request_id = request_id_arg(args)?;
    let status = choice_arg(
        args,
        "status",
        &REQUEST_STATUSES,
        "Status de solicitação LGPD inválido.",
    )?;
    let limit = limit_arg(args, DEFAULT_LIMIT, MAX_LIMIT);

    let rows = load_requests(ctx.firm_id, request_id, status.as_deref(), limit).await?;
    let (citations, items): (Vec<_>, Vec<_>) = rows.iter().map(request_entry).unzip();
    Ok(ToolExecutionOutput::cited(
        json!({ "found": !items.is_empty(), "items": items }),
        citations,
    ))
}

/// Unlike other ids, a wrong one is an error: the list without the filter would show other people's requests.
fn request_id_arg(args: &Value) -> Result<Option<i64>, ToolStop> {
    match args.get("request_id") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => match value.as_i64() {
            Some(id) if id > 0 => Ok(Some(id)),
            _ => Err(error_output("Informe um identificador numérico válido para a solicitação LGPD.").into()),
        },
    }
}

async fn load_requests(
    firm_id: i64,
    request_id: Option<i64>,
    status: Option<&str>,
    limit: i64,
) -> laravel::Result<Vec<DataSubjectRequest>> {
    let query = DataSubjectRequest::query().filter(DataSubjectRequest::firm_id.eq(firm_id));
    let query = match request_id {
        Some(id) => query.filter(DataSubjectRequest::id.eq(id)),
        None => query,
    };
    let query = match status {
        Some(st) => query.filter(DataSubjectRequest::status.eq(st.to_string())),
        None => query,
    };
    query
        .order_by(DataSubjectRequest::id.desc())
        .limit(limit as u64)
        .get()
        .await
}

fn legal_basis_note(request_type: &str) -> &'static str {
    match request_type.trim() {
        "confirmacao" | "acesso" => "Art. 18, I e II, e Art. 19, II, da LGPD (Lei nº 13.709/2018)",
        "correcao" => "Art. 18, III, da LGPD (Lei nº 13.709/2018)",
        "anonimizacao" | "bloqueio" | "eliminacao" => "Art. 18, IV e VI, da LGPD (Lei nº 13.709/2018)",
        "portabilidade" => "Art. 18, V, da LGPD (Lei nº 13.709/2018)",
        "revogacao_consentimento" => "Art. 18, IX, e Art. 8º, § 5º, da LGPD (Lei nº 13.709/2018)",
        _ => "Art. 18 da LGPD (Lei nº 13.709/2018) — verificar inciso específico na revisão jurídica",
    }
}

fn request_entry(row: &DataSubjectRequest) -> (ToolCitation, Value) {
    let ref_key = format!("lgpd:{}", row.id);
    let citation = ToolCitation::internal(
        ref_key.clone(),
        "lgpd_request",
        row.id,
        format!("Solicitação LGPD #{} ({})", row.id, row.request_type),
        "/adm/lgpd".to_string(),
    );
    let item = json!({
        "source_ref": ref_key,
        "id": row.id,
        "request_type": row.request_type,
        "channel": row.channel,
        "status": row.status,
        "received_on": row.received_on.to_string(),
        "due_at": row.due_on.to_string(),
        "created_at": row.created_at.to_string(),
        "identity_verified": row.identity_verified_at.is_some(),
        "legal_basis_note": legal_basis_note(&row.request_type),
    });
    (citation, item)
}

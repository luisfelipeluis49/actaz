use super::*;
use crate::services::connectors::ExternalItem;

/// Trimmed string argument, or `None` when missing or blank (unlike [`str_arg`], borrows the call).
fn trimmed_arg<'a>(call: &'a ToolCall, key: &str) -> Option<&'a str> {
    call.arguments
        .get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

pub(super) async fn execute_rag_search(
    user: &User,
    firm_id: i64,
    provider: &dyn LlmProvider,
    embedding_model: &str,
    requested_case_id: Option<i64>,
    call: &ToolCall,
) -> laravel::Result<ToolExecutionOutput> {
    let Some(query) = trimmed_arg(call, "query") else {
        return Ok(proposal_error("Informe query para buscar documentos."));
    };

    let mut touched_case_ids = Vec::new();
    if let Some(case_id) = requested_case_id {
        if let Some(stop) = case_gate(user, firm_id, case_id).await? {
            return Ok(stop);
        }
        touched_case_ids.push(case_id);
    }

    let filters = SearchFilters {
        legal_case_id: requested_case_id,
        source_types: requested_source_types(call),
        limit: rag::DEFAULT_SEARCH_LIMIT,
    };
    let hits = rag::search(
        user,
        firm_id,
        provider,
        embedding_model,
        DEFAULT_EMBEDDING_DIMENSIONS,
        query,
        filters,
    )
    .await?;
    Ok(rag_output(hits, touched_case_ids))
}

fn requested_source_types(call: &ToolCall) -> Vec<String> {
    call.arguments
        .get("source_types")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Turns search hits into the tool output, recording every case and source the hits touched.
fn rag_output(hits: Vec<rag::SearchHit>, mut touched_case_ids: Vec<i64>) -> ToolExecutionOutput {
    let mut citations = Vec::with_capacity(hits.len());
    let mut items = Vec::with_capacity(hits.len());
    let mut touched_sources = Vec::with_capacity(hits.len());
    for hit in hits {
        if let Some(cid) = hit.legal_case_id {
            touched_case_ids.push(cid);
        } else if hit.source_type == SOURCE_LEGAL_CASE {
            touched_case_ids.push(hit.source_id);
        }
        touched_sources.push((hit.source_type.clone(), hit.source_id, hit.legal_case_id));
        if let Some((citation, item)) = rag_hit_entry(hit) {
            citations.push(citation);
            items.push(item);
        }
    }
    ToolExecutionOutput {
        outcome: "ok",
        result: json!({ "hits": items }),
        citations,
        touched_case_ids,
        touched_sources,
    }
}

/// Citation plus JSON item for a search hit; `None` for source types the agent cannot cite.
fn rag_hit_entry(hit: rag::SearchHit) -> Option<(ToolCitation, Value)> {
    let (kind, href) = match hit.source_type.as_str() {
        SOURCE_LEGAL_CASE => ("processo", format!("/erp/juridico/cases/{}", hit.source_id)),
        SOURCE_PUBLICATION => ("publicacao", format!("/erp/juridico/publicacoes/{}", hit.source_id)),
        SOURCE_VAULT_DOCUMENT => ("documento", "/erp/juridico/documentos".to_string()),
        SOURCE_FIRM_MEMORY => ("memoria", "/erp/juridico/memoria".to_string()),
        _ => return None,
    };
    let ref_key = format!("{kind}:{}", hit.source_id);
    let citation = ToolCitation {
        ref_key: ref_key.clone(),
        kind: kind.to_string(),
        id: hit.source_id,
        label: hit.title.clone(),
        href,
    };
    let item = json!({
        "source_ref": ref_key,
        "source_type": hit.source_type,
        "source_id": hit.source_id,
        "legal_case_id": hit.legal_case_id,
        "title": hit.title,
        "snippet": hit.snippet,
        "distance": hit.distance,
    });
    Some((citation, item))
}

pub(super) async fn execute_external_search(
    user: &User,
    firm_id: i64,
    connector_transport: Option<std::sync::Arc<dyn ConnectorTransport>>,
    call: &ToolCall,
) -> laravel::Result<ToolExecutionOutput> {
    if !ConnectorPolicy::use_connectors(user, firm_id).await {
        return Ok(denied_output(
            "Permissão conectores.usar necessária para buscar arquivos externos.",
        ));
    }

    let config = laravel::config();
    let ms_config = config.section::<MicrosoftConnector>();
    let firm = Firm::find(firm_id).await?;
    if !effective_microsoft_enabled(ms_config, firm.as_ref()) {
        return Ok(not_configured_output());
    }

    let Some(query) = trimmed_arg(call, "query") else {
        return Ok(proposal_error("Informe o termo de busca."));
    };
    let drive_id = trimmed_arg(call, "drive_id");

    let transport = transport_or_default(connector_transport);
    let items = match list_external(transport, ms_config, firm_id, user.id, drive_id, query).await {
        Ok(items) => items,
        Err(output) => return Ok(output),
    };
    audit_agent_search(firm_id, user.id, drive_id).await;

    let metadata: Vec<Value> = items.into_iter().take(25).map(external_item_json).collect();
    Ok(ToolExecutionOutput::bare(
        "ok",
        json!({ "connected": true, "items": metadata }),
    ))
}

#[allow(clippy::result_large_err)]
/// Lists the drive items, or the tool output explaining why Microsoft 365 could not be searched.
async fn list_external(
    transport: std::sync::Arc<dyn ConnectorTransport>,
    ms_config: &MicrosoftConnector,
    firm_id: i64,
    user_id: i64,
    drive_id: Option<&str>,
    query: &str,
) -> Result<Vec<ExternalItem>, ToolExecutionOutput> {
    let token = oauth::get_valid_access_token(transport.as_ref(), ms_config, firm_id, user_id).await;
    let access_token = token.map_err(token_error_output)?;
    let connector = MicrosoftGraphConnector::new(transport);
    connector
        .list_items(&access_token, drive_id, None, Some(query))
        .await
        .map_err(list_error_output)
}

fn not_configured_output() -> ToolExecutionOutput {
    ToolExecutionOutput::bare(
        "not_configured",
        json!({
            "connected": false,
            "message": "Conector Microsoft 365 não configurado para este escritório.",
        }),
    )
}

fn transport_or_default(
    given: Option<std::sync::Arc<dyn ConnectorTransport>>,
) -> std::sync::Arc<dyn ConnectorTransport> {
    match given {
        Some(t) => t,
        None if laravel::config().app.env == laravel::config::app::Environment::Testing => {
            std::sync::Arc::new(NoNetworkConnectorTransport)
        }
        None => std::sync::Arc::new(ReqwestConnectorTransport),
    }
}

async fn audit_agent_search(firm_id: i64, user_id: i64, drive_id: Option<&str>) {
    let event = AUDIT_EVENT_AGENT_SEARCH;
    let drive = drive_id.map(str::to_string);
    let _ = ConnectorAuditLog::record(firm_id, user_id, PROVIDER_MICROSOFT_365, event, drive, None, None, None).await;
}

fn not_connected_output() -> ToolExecutionOutput {
    ToolExecutionOutput::bare(
        "not_connected",
        json!({
            "connected": false,
            "message": "Microsoft 365 não conectado para este usuário.",
        }),
    )
}

fn connector_failure_output(err: ConnectorError) -> ToolExecutionOutput {
    ToolExecutionOutput::bare("error", json!({ "error": err.to_string() }))
}

fn token_error_output(err: ConnectorError) -> ToolExecutionOutput {
    match err {
        ConnectorError::ReconnectRequired | ConnectorError::NotConfigured => not_connected_output(),
        err => connector_failure_output(err),
    }
}

fn list_error_output(err: ConnectorError) -> ToolExecutionOutput {
    match err {
        ConnectorError::Unauthorized | ConnectorError::ReconnectRequired => not_connected_output(),
        err => connector_failure_output(err),
    }
}

fn external_item_json(item: ExternalItem) -> Value {
    json!({
        "opaque_ref": format!("{}:{}", item.drive_id, item.item_id),
        "name": item.name,
        "path": item.path,
        "modified_at": item.modified_at,
        "is_folder": item.is_folder,
        "size_bytes": item.size_bytes,
    })
}

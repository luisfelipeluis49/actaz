use super::*;

pub(super) async fn execute_rag_search(
    user: &User,
    firm_id: i64,
    provider: &dyn LlmProvider,
    embedding_model: &str,
    requested_case_id: Option<i64>,
    call: &ToolCall,
) -> laravel::Result<ToolExecutionOutput> {
    let query = call
        .arguments
        .get("query")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    if query.is_empty() {
        return Ok(ToolExecutionOutput {
            outcome: "error",
            result: json!({ "error": "Informe query para buscar documentos." }),
            citations: Vec::new(),
            touched_case_ids: Vec::new(),
            touched_sources: Vec::new(),
        });
    }

    let mut touched_case_ids = Vec::new();
    if let Some(case_id) = requested_case_id {
        match resolve_case(user, firm_id, case_id).await? {
            CaseAccess::NotFound => {
                return Ok(ToolExecutionOutput {
                    outcome: "not_found",
                    result: json!({ "error": "Processo não encontrado." }),
                    citations: Vec::new(),
                    touched_case_ids: Vec::new(),
                    touched_sources: Vec::new(),
                });
            }
            CaseAccess::Sealed { id } => {
                return Ok(ToolExecutionOutput {
                    outcome: "sealed_placeholder",
                    result: json!({
                        "legal_case_id": id,
                        "sealed": true,
                        "message": SEALED_PLACEHOLDER,
                    }),
                    citations: vec![ToolCitation {
                        ref_key: format!("processo:{id}"),
                        kind: "processo".to_string(),
                        id,
                        label: format!("{SEALED_PLACEHOLDER} (#{id})"),
                        href: format!("/erp/juridico/cases/{id}"),
                    }],
                    touched_case_ids: vec![id],
                    touched_sources: Vec::new(),
                });
            }
            CaseAccess::Open(open_case) => {
                touched_case_ids.push(open_case.id);
            }
        }
    }

    let source_types = call
        .arguments
        .get("source_types")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let hits = rag::search(
        user,
        firm_id,
        provider,
        embedding_model,
        DEFAULT_EMBEDDING_DIMENSIONS,
        query,
        SearchFilters {
            legal_case_id: requested_case_id,
            source_types,
            limit: rag::DEFAULT_SEARCH_LIMIT,
        },
    )
    .await?;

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
        let (kind, href) = match hit.source_type.as_str() {
            SOURCE_LEGAL_CASE => ("processo", format!("/erp/juridico/cases/{}", hit.source_id)),
            SOURCE_PUBLICATION => ("publicacao", format!("/erp/juridico/publicacoes/{}", hit.source_id)),
            SOURCE_VAULT_DOCUMENT => ("documento", "/erp/juridico/documentos".to_string()),
            SOURCE_FIRM_MEMORY => ("memoria", "/erp/juridico/memoria".to_string()),
            _ => continue,
        };
        let ref_key = format!("{kind}:{}", hit.source_id);
        citations.push(ToolCitation {
            ref_key: ref_key.clone(),
            kind: kind.to_string(),
            id: hit.source_id,
            label: hit.title.clone(),
            href,
        });
        items.push(json!({
            "source_ref": ref_key,
            "source_type": hit.source_type,
            "source_id": hit.source_id,
            "legal_case_id": hit.legal_case_id,
            "title": hit.title,
            "snippet": hit.snippet,
            "distance": hit.distance,
        }));
    }

    Ok(ToolExecutionOutput {
        outcome: "ok",
        result: json!({ "hits": items }),
        citations,
        touched_case_ids,
        touched_sources,
    })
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
        return Ok(ToolExecutionOutput {
            outcome: "not_configured",
            result: json!({
                "connected": false,
                "message": "Conector Microsoft 365 não configurado para este escritório.",
            }),
            citations: Vec::new(),
            touched_case_ids: Vec::new(),
            touched_sources: Vec::new(),
        });
    }

    let query = call
        .arguments
        .get("query")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    if query.is_empty() {
        return Ok(ToolExecutionOutput {
            outcome: "error",
            result: json!({ "error": "Informe o termo de busca." }),
            citations: Vec::new(),
            touched_case_ids: Vec::new(),
            touched_sources: Vec::new(),
        });
    }
    let drive_id = call
        .arguments
        .get("drive_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|v| !v.is_empty());

    let transport: std::sync::Arc<dyn ConnectorTransport> = match connector_transport {
        Some(t) => t,
        None if config.app.env == laravel::config::app::Environment::Testing => {
            std::sync::Arc::new(NoNetworkConnectorTransport)
        }
        None => std::sync::Arc::new(ReqwestConnectorTransport),
    };

    let access_token = match oauth::get_valid_access_token(transport.as_ref(), ms_config, firm_id, user.id).await {
        Ok(token) => token,
        Err(ConnectorError::ReconnectRequired | ConnectorError::NotConfigured) => {
            return Ok(ToolExecutionOutput {
                outcome: "not_connected",
                result: json!({
                    "connected": false,
                    "message": "Microsoft 365 não conectado para este usuário.",
                }),
                citations: Vec::new(),
                touched_case_ids: Vec::new(),
                touched_sources: Vec::new(),
            });
        }
        Err(err) => {
            return Ok(ToolExecutionOutput {
                outcome: "error",
                result: json!({ "error": err.to_string() }),
                citations: Vec::new(),
                touched_case_ids: Vec::new(),
                touched_sources: Vec::new(),
            });
        }
    };

    let connector = MicrosoftGraphConnector::new(transport);
    let items = match connector.list_items(&access_token, drive_id, None, Some(query)).await {
        Ok(items) => items,
        Err(ConnectorError::Unauthorized | ConnectorError::ReconnectRequired) => {
            return Ok(ToolExecutionOutput {
                outcome: "not_connected",
                result: json!({
                    "connected": false,
                    "message": "Microsoft 365 não conectado para este usuário.",
                }),
                citations: Vec::new(),
                touched_case_ids: Vec::new(),
                touched_sources: Vec::new(),
            });
        }
        Err(err) => {
            return Ok(ToolExecutionOutput {
                outcome: "error",
                result: json!({ "error": err.to_string() }),
                citations: Vec::new(),
                touched_case_ids: Vec::new(),
                touched_sources: Vec::new(),
            });
        }
    };

    let _ = ConnectorAuditLog::record(
        firm_id,
        user.id,
        PROVIDER_MICROSOFT_365,
        AUDIT_EVENT_AGENT_SEARCH,
        drive_id.map(str::to_string),
        None,
        None,
        None,
    )
    .await;

    let metadata: Vec<Value> = items
        .into_iter()
        .take(25)
        .map(|item| {
            json!({
                "opaque_ref": format!("{}:{}", item.drive_id, item.item_id),
                "name": item.name,
                "path": item.path,
                "modified_at": item.modified_at,
                "is_folder": item.is_folder,
                "size_bytes": item.size_bytes,
            })
        })
        .collect();

    Ok(ToolExecutionOutput {
        outcome: "ok",
        result: json!({
            "connected": true,
            "items": metadata,
        }),
        citations: Vec::new(),
        touched_case_ids: Vec::new(),
        touched_sources: Vec::new(),
    })
}

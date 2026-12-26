//! Documentos: the vault, the documents a case still needs, and the semantic search over what the firm indexed.

use crate::models::agent_runtime::PROPOSAL_KIND_SAVE_VAULT_DRAFT;
use crate::models::rag_chunk::{SOURCE_FIRM_MEMORY, SOURCE_LEGAL_CASE, SOURCE_PUBLICATION, SOURCE_VAULT_DOCUMENT};
use crate::models::{
    DocumentRequirement, DocumentRequirementPolicy, DocumentValidationResult, LEVEL_SIGILOSO, VaultDocument,
    VaultDocumentPolicy,
};
use crate::services::agent_runtime::proposals::SaveVaultDraftProposalPayload;
use crate::services::agents::DEFAULT_EMBEDDING_DIMENSIONS;
use crate::services::rag::{self, SearchFilters};
use crate::services::vault::{self, DOCUMENT_KINDS};

use super::propose::{PreparedProposal, payload_json, title_arg};
use super::*;

pub(super) const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "list_case_documents",
        title: "Listando os documentos do processo",
        description: "Lista apenas os metadados dos documentos do Cofre vinculados ao processo.",
        input_schema: cases::case_id_schema,
        effect: ToolEffect::Read,
        permission: Some("law.vault.view"),
        module: "documentos",
        run: |ctx, args| Box::pin(case_documents(ctx, args)),
    },
    ToolSpec {
        name: "documentos_exigidos",
        title: "Conferindo os documentos exigidos",
        description: "Lista status e achados de validação dos documentos exigidos do processo (sem conteúdo de arquivos).",
        input_schema: cases::case_id_schema,
        effect: ToolEffect::Read,
        permission: Some("law.cases.view"),
        module: "documentos",
        run: |ctx, args| Box::pin(required_documents(ctx, args)),
    },
    ToolSpec {
        name: "buscar_documentos",
        title: "Buscando nos documentos do escritório",
        description: "Busca semântica em documentos do Cofre, processos, publicações e memória do escritório.",
        input_schema: search_schema,
        effect: ToolEffect::Read,
        permission: None,
        module: "documentos",
        run: |ctx, args| Box::pin(search(ctx, args)),
    },
    ToolSpec {
        name: "propose_vault_draft",
        title: "Preparando um rascunho para aprovação",
        description: "Propõe salvar um rascunho de texto como documento no Cofre vinculado ao processo (requer aprovação humana).",
        input_schema: draft_schema,
        effect: ToolEffect::Propose,
        permission: Some("law.vault.manage"),
        module: "documentos",
        run: |ctx, args| Box::pin(propose_draft(ctx, args)),
    },
];

async fn case_documents(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    let allowed = VaultDocumentPolicy::view(ctx.user, &ctx.firm_id).await;
    let denial = "Permissão law.vault.view necessária para listar documentos do Cofre.";
    let open_case = cases::require_open_case(ctx, args, allowed, denial).await?;
    let case_id = open_case.id;

    let documents = VaultDocument::query()
        .filter(
            VaultDocument::firm_id.eq(ctx.firm_id)
                & VaultDocument::legal_case_id.eq(Some(case_id))
                & VaultDocument::deleted_at.is_null()
                & VaultDocument::erased_at.is_null()
                & VaultDocument::confidentiality_level.ne(LEVEL_SIGILOSO),
        )
        .order_by(VaultDocument::id.desc())
        .limit(30)
        .get()
        .await?;
    let mut citations = Vec::new();
    let mut items = Vec::new();
    for document in documents {
        if document.confidentiality_level == LEVEL_SIGILOSO || !document.is_visible_to(ctx.user).await? {
            continue;
        }
        let (citation, item) = document_entry(&document);
        citations.push(citation);
        items.push(item);
    }
    citations.push(cases::citation_of(open_case.id, &open_case.title));
    Ok(ToolExecutionOutput::for_case(
        json!({ "legal_case_id": case_id, "documents": items }),
        citations,
        case_id,
    ))
}

fn document_entry(document: &VaultDocument) -> (ToolCitation, Value) {
    let ref_key = format!("documento:{}", document.id);
    let title = vault::title_or_number(document);
    let citation = ToolCitation::internal(
        ref_key.clone(),
        "documento",
        document.id,
        format!("Documento #{}: {title}", document.id),
        "/erp/juridico/documentos".to_string(),
    );
    let item = json!({
        "source_ref": ref_key,
        "id": document.id,
        "title": title,
        "kind": document.kind,
        "mime_type": document.mime_type,
        "size_bytes": document.size_bytes,
        "created_at": document.created_at.to_string(),
    });
    (citation, item)
}

async fn required_documents(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    let allowed = DocumentRequirementPolicy::view_any(ctx.user, ctx.firm_id).await;
    let denial = "Permissão necessária para consultar documentos exigidos do processo.";
    let open_case = cases::require_open_case(ctx, args, allowed, denial).await?;
    let case_id = open_case.id;

    let requirements = DocumentRequirement::query()
        .filter(DocumentRequirement::firm_id.eq(ctx.firm_id) & DocumentRequirement::legal_case_id.eq(case_id))
        .order_by(DocumentRequirement::id.asc())
        .limit(50)
        .get()
        .await?;
    let mut items = Vec::with_capacity(requirements.len());
    for requirement in requirements {
        let finding = latest_validation_finding(ctx.firm_id, requirement.id).await?;
        items.push(json!({
            "id": requirement.id,
            "label": requirement.label_or_kind(),
            "expected_kind": requirement.expected_kind,
            "status": requirement.status,
            "manual_validation": requirement.manual_validation,
            "vault_document_id": requirement.vault_document_id,
            "latest_finding": finding,
        }));
    }
    Ok(ToolExecutionOutput::for_case(
        json!({ "legal_case_id": case_id, "requirements": items }),
        vec![cases::citation_of(open_case.id, &open_case.title)],
        case_id,
    ))
}

/// "No issues" would be wrong: the check found something that nobody can read now (#519).
const UNREADABLE_ISSUES: &str = "A lista de problemas desta verificação não pôde ser lida.";

async fn latest_validation_finding(firm_id: i64, requirement_id: i64) -> laravel::Result<Option<Value>> {
    let latest = DocumentValidationResult::query()
        .filter(
            DocumentValidationResult::firm_id.eq(firm_id) & DocumentValidationResult::requirement_id.eq(requirement_id),
        )
        .order_by(DocumentValidationResult::id.desc())
        .first()
        .await?;
    Ok(latest.map(|res| {
        let issues = res.issues().unwrap_or_else(|_| vec![UNREADABLE_ISSUES.to_owned()]);
        json!({
            "outcome": res.outcome,
            "detected_kind": res.detected_kind,
            "kind_matches": res.kind_matches,
            "legibility": res.legibility,
            "within_max_age": res.within_max_age,
            "holder_name_matches": res.holder_name_matches,
            "completeness": res.completeness,
            "confidence": res.confidence,
            "issues": issues,
        })
    }))
}

fn search_schema() -> Value {
    let source_types = json!({ "type": "array", "items": { "type": "string" } });
    json!({
        "type": "object",
        "properties": {
            "query": { "type": "string", "description": "Consulta semântica" },
            "legal_case_id": { "type": "integer", "description": "ID opcional do processo" },
            "source_types": source_types
        },
        "required": ["query"]
    })
}

async fn search(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    let query = str_arg(args, "query").ok_or_else(|| error_output("Informe query para buscar documentos."))?;
    let case_id = ctx.case_id(args);
    if let Some(case_id) = case_id {
        cases::open_case(ctx, case_id).await?;
    }
    let filters = SearchFilters {
        legal_case_id: case_id,
        source_types: requested_source_types(args),
        limit: rag::DEFAULT_SEARCH_LIMIT,
    };
    let hits = if ctx.unsealed_only {
        rag::search_lexical(ctx.user, ctx.firm_id, &query, filters).await?
    } else {
        rag::search(
            ctx.user,
            ctx.firm_id,
            ctx.provider,
            ctx.embedding_model,
            DEFAULT_EMBEDDING_DIMENSIONS,
            &query,
            filters,
        )
        .await?
    };
    Ok(search_output(hits, case_id.into_iter().collect()))
}

fn requested_source_types(args: &Value) -> Vec<String> {
    args.get("source_types")
        .and_then(Value::as_array)
        .map(|types| types.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

/// Turns search hits into the tool output, recording every case and source the hits touched.
fn search_output(hits: Vec<rag::SearchHit>, mut touched_case_ids: Vec<i64>) -> ToolExecutionOutput {
    let mut citations = Vec::with_capacity(hits.len());
    let mut items = Vec::with_capacity(hits.len());
    let mut touched_sources = Vec::with_capacity(hits.len());
    for hit in hits {
        if let Some(case_id) = hit.legal_case_id {
            touched_case_ids.push(case_id);
        } else if hit.source_type == SOURCE_LEGAL_CASE {
            touched_case_ids.push(hit.source_id);
        }
        touched_sources.push((hit.source_type.clone(), hit.source_id, hit.legal_case_id));
        if let Some((citation, item)) = hit_entry(hit) {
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
fn hit_entry(hit: rag::SearchHit) -> Option<(ToolCitation, Value)> {
    let (kind, href) = match hit.source_type.as_str() {
        SOURCE_LEGAL_CASE => ("processo", format!("/erp/juridico/cases/{}", hit.source_id)),
        SOURCE_PUBLICATION => ("publicacao", format!("/erp/juridico/publicacoes/{}", hit.source_id)),
        SOURCE_VAULT_DOCUMENT => ("documento", "/erp/juridico/documentos".to_string()),
        SOURCE_FIRM_MEMORY => ("memoria", "/erp/juridico/memoria".to_string()),
        _ => return None,
    };
    let ref_key = format!("{kind}:{}", hit.source_id);
    let citation = ToolCitation::internal(ref_key.clone(), kind, hit.source_id, hit.title.clone(), href);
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

fn draft_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "legal_case_id": { "type": "integer", "description": "ID do processo no ERP" },
            "title": { "type": "string", "description": "Título do documento (até 255 caracteres)" },
            "kind": { "type": "string", "enum": DOCUMENT_KINDS },
            "content": {
                "type": "string",
                "description": "Texto integral do rascunho, com até cerca de 8.000 caracteres"
            }
        },
        "required": ["legal_case_id", "title", "content"]
    })
}

async fn propose_draft(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    let case_id = ctx.case_id(args);
    let run = propose::proposing_run(ctx, case_id).await?.run;
    let case_id = case_id.ok_or_else(|| error_output("Informe legal_case_id para propor um rascunho no Cofre."))?;
    let invalid = || error_output("Informe título (até 255 caracteres) e conteúdo do rascunho.");
    let title = title_arg(args).ok_or_else(invalid)?;
    let content = str_arg(args, "content").ok_or_else(invalid)?;
    let payload = SaveVaultDraftProposalPayload {
        legal_case_id: case_id,
        title: title.clone(),
        kind: document_kind_arg(args),
        content,
    };
    let prepared = PreparedProposal {
        case_id: Some(case_id),
        contact_id: None,
        kind: PROPOSAL_KIND_SAVE_VAULT_DRAFT,
        summary: format!("Salvar rascunho no Cofre: {title}"),
        payload_json: payload_json(&payload),
        title,
        echo_case_id: true,
    };
    propose::record(ctx, &run, prepared).await
}

pub(super) fn document_kind_arg(args: &Value) -> String {
    str_arg(args, "kind")
        .filter(|kind| DOCUMENT_KINDS.contains(&kind.as_str()))
        .unwrap_or_else(|| "other".to_string())
}

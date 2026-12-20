//! Read-only agent tool `buscar_autoridade_juridica` (#215, ADR 0080).
//!
//! Queries the global official STF/STJ legal-authority corpus without ever accepting
//! or logging client personal data.

use crate::models::{COURTS, KINDS};
use crate::services::legal_authorities::{
    AuthoritySearchFilters, AuthoritySearchHit, MAX_QUERY_CHARS, search_authorities,
};

use super::*;

const DEFAULT_TOOL_LIMIT: i64 = 5;
const MAX_TOOL_LIMIT: i64 = 10;

pub(super) async fn execute_authority_search(call: &ToolCall) -> laravel::Result<ToolExecutionOutput> {
    let Some(query) = str_arg(call, "query") else {
        return Ok(proposal_error(
            "Informe query (tema jurídico, súmula ou número de tema) para consultar o acervo oficial.",
        ));
    };
    if query.chars().count() > MAX_QUERY_CHARS {
        return Ok(proposal_error(
            "A consulta excede o limite de 500 caracteres. Resuma o tema jurídico ou informe o número da súmula.",
        ));
    }

    let court = match parse_court(call) {
        Ok(value) => value,
        Err(msg) => return Ok(proposal_error(msg)),
    };
    let kind = match parse_kind(call) {
        Ok(value) => value,
        Err(msg) => return Ok(proposal_error(msg)),
    };
    let limit = parse_limit(call);

    let filters = AuthoritySearchFilters {
        court,
        kind,
        validity_status: None,
        limit,
    };
    let hits = search_authorities(&query, &filters).await?;
    Ok(build_authority_output(hits))
}

fn parse_court(call: &ToolCall) -> Result<Option<String>, &'static str> {
    let Some(raw) = str_arg(call, "court") else {
        return Ok(None);
    };
    let upper = raw.to_ascii_uppercase();
    if COURTS.contains(&upper.as_str()) {
        Ok(Some(upper))
    } else {
        Err("Tribunal inválido. Utilize STF ou STJ.")
    }
}

fn parse_kind(call: &ToolCall) -> Result<Option<String>, &'static str> {
    let Some(raw) = str_arg(call, "kind") else {
        return Ok(None);
    };
    let lower = raw.to_ascii_lowercase();
    if KINDS.contains(&lower.as_str()) {
        Ok(Some(lower))
    } else {
        Err("Tipo inválido. Utilize sumula, sumula_vinculante, tese, tema_repetitivo ou repercussao_geral.")
    }
}

fn parse_limit(call: &ToolCall) -> i64 {
    call.arguments
        .get("limit")
        .and_then(|v| v.as_i64())
        .map(|n| n.clamp(1, MAX_TOOL_LIMIT))
        .unwrap_or(DEFAULT_TOOL_LIMIT)
}

fn build_authority_output(hits: Vec<AuthoritySearchHit>) -> ToolExecutionOutput {
    if hits.is_empty() {
        return ToolExecutionOutput::bare(
            "ok",
            json!({
                "found": false,
                "message": "Nenhuma autoridade jurídica encontrada no acervo oficial para a consulta.",
                "items": [],
            }),
        );
    }

    let mut citations = Vec::with_capacity(hits.len());
    let mut items = Vec::with_capacity(hits.len());
    for hit in hits {
        let (citation, item) = authority_hit_entry(hit);
        citations.push(citation);
        items.push(item);
    }

    ToolExecutionOutput {
        outcome: "ok",
        result: json!({
            "found": true,
            "disclaimer": "Resultados do acervo oficial servem apenas como apoio à revisão do advogado responsável; confirme sempre a vigência antes de citar.",
            "items": items,
        }),
        citations,
        touched_case_ids: Vec::new(),
        touched_sources: Vec::new(),
    }
}

fn authority_hit_entry(hit: AuthoritySearchHit) -> (ToolCitation, Value) {
    let ref_key = format!("autoridade:{}", hit.id);
    let citation = ToolCitation {
        ref_key: ref_key.clone(),
        kind: "legal_authority".to_string(),
        id: hit.id,
        label: format!("{} — {} ({})", hit.court, hit.identifier, hit.title),
        href: format!("/erp/juridico/autoridades/{}", hit.id),
        source_url: Some(hit.source_url.clone()),
        retrieved_at: Some(hit.retrieved_at.clone()),
        validity_status: Some(hit.validity_status.clone()),
        validity_checked_at: hit.validity_checked_at.clone(),
        validity_warning: hit.validity_warning.clone(),
    };
    let item = json!({
        "source_ref": ref_key,
        "id": hit.id,
        "court": hit.court,
        "kind": hit.kind,
        "kind_label": hit.kind_label,
        "identifier": hit.identifier,
        "title": hit.title,
        "enunciado": hit.enunciado,
        "source_url": hit.source_url,
        "edition": hit.edition,
        "published_on": hit.published_on,
        "validity_status": hit.validity_status,
        "validity_status_label": hit.validity_status_label,
        "validity_checked_at": hit.validity_checked_at,
        "retrieved_at": hit.retrieved_at,
        "validity_warning": hit.validity_warning,
    });
    (citation, item)
}

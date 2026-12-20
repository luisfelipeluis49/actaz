//! Native Rust read-only agent tools `buscar_norma` and `ler_artigo` (#216, ADR 0081).
//!
//! Queries the global versioned federal legislation corpus strictly with norm names/numbers
//! (rejecting client PII) and never guesses when a norm or article is absent.

use crate::models::NORM_TYPES;
use crate::services::federal_legislation::{
    LegislationError, MAX_QUERY_CHARS, NormSearchHit, ReadArticleHit, ReadArticleOutcome, ReadArticleRequest,
    contains_client_pii, read_article, search_norms,
};

use super::*;

const DEFAULT_TOOL_LIMIT: i64 = 5;
const MAX_TOOL_LIMIT: i64 = 10;

pub(super) async fn execute_norm_search(call: &ToolCall) -> laravel::Result<ToolExecutionOutput> {
    let Some(query) = str_arg(call, "query") else {
        return Ok(proposal_error(
            "Informe query (nome, sigla ou número da norma federal) para consultar o acervo oficial.",
        ));
    };
    if query.chars().count() > MAX_QUERY_CHARS {
        return Ok(proposal_error(
            "A consulta excede o limite de 200 caracteres. Informe apenas o nome, sigla ou número da norma.",
        ));
    }
    if contains_client_pii(&query) {
        return Ok(proposal_error(
            "A consulta de legislação deve conter apenas nomes ou números de normas, nunca dados pessoais de clientes ou números de processo.",
        ));
    }
    let norm_type = match parse_norm_type(call) {
        Ok(value) => value,
        Err(msg) => return Ok(proposal_error(msg)),
    };
    let limit = parse_limit(call);

    match search_norms(&query, norm_type.as_deref(), limit).await {
        Ok(hits) => Ok(build_norm_search_output(hits)),
        Err(LegislationError::PiiInQuery) => Ok(proposal_error(
            "A consulta de legislação deve conter apenas nomes ou números de normas, nunca dados pessoais de clientes ou números de processo.",
        )),
        Err(LegislationError::QueryTooLong(_)) => Ok(proposal_error("A consulta excede o limite de 200 caracteres.")),
        Err(err) => Err(laravel::Error::msg(err.to_string())),
    }
}

pub(super) async fn execute_read_article(call: &ToolCall) -> laravel::Result<ToolExecutionOutput> {
    let Some(norm) = str_arg(call, "norm") else {
        return Ok(proposal_error(
            "Informe norm (sigla, URN ou número da lei, ex.: CPC/2015 ou Lei 13.709/2018).",
        ));
    };
    let Some(article) = str_arg(call, "article") else {
        return Ok(proposal_error(
            "Informe article (número do artigo, ex.: 219 ou Art. 18).",
        ));
    };
    let req = ReadArticleRequest {
        norm,
        article,
        paragraph: str_arg(call, "paragraph"),
        inciso: str_arg(call, "inciso"),
        alinea: str_arg(call, "alinea"),
    };
    if let Some(err) = validate_read_article_args(&req) {
        return Ok(err);
    }
    match read_article(&req).await {
        Ok(ReadArticleOutcome::Found(hit)) => Ok(build_article_found_output(*hit)),
        Ok(ReadArticleOutcome::NotFound { reason_pt_br }) => Ok(build_article_not_found_output(reason_pt_br)),
        Err(LegislationError::PiiInQuery) => Ok(proposal_error(
            "Os parâmetros de leitura de artigo devem conter apenas referências normativas, nunca dados pessoais de clientes ou números de processo.",
        )),
        Err(LegislationError::QueryTooLong(_)) => Ok(proposal_error(
            "Os parâmetros de leitura de artigo excedem o limite de 200 caracteres. Informe apenas referências normativas.",
        )),
        Err(err) => Err(laravel::Error::msg(err.to_string())),
    }
}

fn validate_read_article_args(req: &ReadArticleRequest) -> Option<ToolExecutionOutput> {
    let params = [
        Some(req.norm.as_str()),
        Some(req.article.as_str()),
        req.paragraph.as_deref(),
        req.inciso.as_deref(),
        req.alinea.as_deref(),
    ];
    for val in params.into_iter().flatten() {
        if val.chars().count() > MAX_QUERY_CHARS {
            return Some(proposal_error(
                "Os parâmetros de leitura de artigo excedem o limite de 200 caracteres. Informe apenas referências normativas.",
            ));
        }
        if contains_client_pii(val) {
            return Some(proposal_error(
                "Os parâmetros de leitura de artigo devem conter apenas referências normativas, nunca dados pessoais de clientes ou números de processo.",
            ));
        }
    }
    None
}

fn parse_norm_type(call: &ToolCall) -> Result<Option<String>, &'static str> {
    let Some(raw) = str_arg(call, "norm_type") else {
        return Ok(None);
    };
    let lower = raw.to_ascii_lowercase();
    if NORM_TYPES.contains(&lower.as_str()) {
        Ok(Some(lower))
    } else {
        Err(
            "Tipo de norma inválido. Utilize constituicao, lei_complementar, lei_ordinaria, decreto_lei, decreto, medida_provisoria ou emenda_constitucional.",
        )
    }
}

fn parse_limit(call: &ToolCall) -> i64 {
    call.arguments
        .get("limit")
        .and_then(|v| v.as_i64())
        .map(|n| n.clamp(1, MAX_TOOL_LIMIT))
        .unwrap_or(DEFAULT_TOOL_LIMIT)
}

fn build_norm_search_output(hits: Vec<NormSearchHit>) -> ToolExecutionOutput {
    if hits.is_empty() {
        return ToolExecutionOutput::bare(
            "ok",
            json!({
                "found": false,
                "message": "Nenhuma norma federal encontrada no acervo oficial para a consulta. Não presuma o texto legal.",
                "items": [],
            }),
        );
    }

    let mut citations = Vec::with_capacity(hits.len());
    let mut items = Vec::with_capacity(hits.len());
    for hit in hits {
        let (citation, item) = norm_hit_entry(hit);
        citations.push(citation);
        items.push(item);
    }

    ToolExecutionOutput {
        outcome: "ok",
        result: json!({
            "found": true,
            "disclaimer": "Resultados do acervo federal oficial servem apenas como apoio à revisão do advogado responsável; confirme sempre a vigência atual no Planalto.",
            "items": items,
        }),
        citations,
        touched_case_ids: Vec::new(),
        touched_sources: Vec::new(),
    }
}

fn norm_hit_entry(hit: NormSearchHit) -> (ToolCitation, Value) {
    let ref_key = format!("norma:{}", hit.id);
    let citation = ToolCitation {
        ref_key: ref_key.clone(),
        kind: "federal_norm".to_string(),
        id: hit.id,
        label: format!("{} — {} (consultado em {})", hit.code, hit.title, hit.fetched_on_br),
        href: format!("/erp/juridico/legislacao/{}", hit.id),
        source_url: Some(hit.source_url.clone()),
        retrieved_at: Some(hit.fetched_at.clone()),
        validity_status: Some(hit.validity_status.clone()),
        validity_checked_at: hit.validity_checked_at.clone(),
        validity_warning: hit.validity_warning.clone(),
    };
    let item = json!({
        "source_ref": ref_key,
        "id": hit.id,
        "urn": hit.urn,
        "norm_type": hit.norm_type,
        "norm_type_label": hit.norm_type_label,
        "code": hit.code,
        "number": hit.number,
        "year": hit.year,
        "title": hit.title,
        "ementa": hit.ementa,
        "source_url": hit.source_url,
        "validity_status": hit.validity_status,
        "validity_status_label": hit.validity_status_label,
        "validity_checked_at": hit.validity_checked_at,
        "fetched_at": hit.fetched_at,
        "fetched_on_br": hit.fetched_on_br,
        "validity_warning": hit.validity_warning,
    });
    (citation, item)
}

fn build_article_not_found_output(reason_pt_br: String) -> ToolExecutionOutput {
    ToolExecutionOutput::bare(
        "ok",
        json!({
            "found": false,
            "message": "Norma ou dispositivo não encontrado no acervo federal oficial. Não presuma o texto do artigo.",
            "detail": reason_pt_br,
        }),
    )
}

fn build_article_found_output(hit: ReadArticleHit) -> ToolExecutionOutput {
    let ref_key = format!("artigo:{}", hit.article_id);
    let combined_warning = (!hit.warnings.is_empty()).then(|| hit.warnings.join(" "));
    let citation = build_article_citation(&hit, &ref_key, combined_warning.clone());
    let result = build_article_result_json(&hit, &ref_key, combined_warning);

    ToolExecutionOutput {
        outcome: "ok",
        result,
        citations: vec![citation],
        touched_case_ids: Vec::new(),
        touched_sources: Vec::new(),
    }
}

fn build_article_citation(hit: &ReadArticleHit, ref_key: &str, warning: Option<String>) -> ToolCitation {
    ToolCitation {
        ref_key: ref_key.to_string(),
        kind: "federal_norm_article".to_string(),
        id: hit.article_id,
        label: hit.citation.clone(),
        href: format!("/erp/juridico/legislacao/{}#art-{}", hit.norm_id, hit.article_key),
        source_url: Some(hit.source_url.clone()),
        retrieved_at: Some(hit.fetched_at.clone()),
        validity_status: Some(hit.validity_status.clone()),
        validity_checked_at: hit.validity_checked_at.clone(),
        validity_warning: warning,
    }
}

fn build_article_result_json(hit: &ReadArticleHit, ref_key: &str, warning: Option<String>) -> Value {
    json!({
        "found": true,
        "source_ref": ref_key,
        "norm_id": hit.norm_id,
        "article_id": hit.article_id,
        "norm_urn": hit.norm_urn,
        "norm_code": hit.norm_code,
        "norm_title": hit.norm_title,
        "article_key": hit.article_key,
        "article_label": hit.article_label,
        "matched_excerpt": hit.matched_excerpt,
        "caput": hit.caput,
        "full_text": hit.full_text,
        "citation": hit.citation,
        "source_url": hit.source_url,
        "fetched_at": hit.fetched_at,
        "fetched_on_br": hit.fetched_on_br,
        "validity_status": hit.validity_status,
        "validity_checked_at": hit.validity_checked_at,
        "revoked": hit.revoked,
        "revoked_by": hit.revoked_by,
        "redacao_dada_por": hit.redacao_dada_por,
        "warnings": hit.warnings,
        "validity_warning": warning,
    })
}

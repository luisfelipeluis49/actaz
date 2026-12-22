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

const DEFAULT_LIMIT: i64 = 5;
const MAX_LIMIT: i64 = 10;

const QUERY_WITH_PII: &str = "A consulta de legislação deve conter apenas nomes ou números de normas, nunca dados pessoais de clientes ou números de processo.";
const ARTICLE_WITH_PII: &str = "Os parâmetros de leitura de artigo devem conter apenas referências normativas, nunca dados pessoais de clientes ou números de processo.";
const ARTICLE_TOO_LONG: &str =
    "Os parâmetros de leitura de artigo excedem o limite de 200 caracteres. Informe apenas referências normativas.";
const INVALID_NORM_TYPE: &str = "Tipo de norma inválido. Utilize constituicao, lei_complementar, lei_ordinaria, decreto_lei, decreto, medida_provisoria ou emenda_constitucional.";

pub(super) const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "buscar_norma",
        title: "Buscando na legislação federal",
        description: "Consulta somente leitura de leis e normas federais brasileiras no acervo oficial versionado. Informe apenas nome, sigla ou número da norma (nunca dados pessoais de clientes ou números de processo).",
        input_schema: norm_schema,
        effect: ToolEffect::Read,
        permission: None,
        module: "legislacao",
        run: |_, args| Box::pin(search(args)),
    },
    ToolSpec {
        name: "ler_artigo",
        title: "Lendo o artigo da lei",
        description: "Lê o texto exato de um artigo (e opcionalmente parágrafo, inciso e alínea) de uma norma federal oficial, retornando data de consulta e avisos de revogação ou redação alterada. Nunca presuma texto quando não encontrado.",
        input_schema: article_schema,
        effect: ToolEffect::Read,
        permission: None,
        module: "legislacao",
        run: |_, args| Box::pin(article(args)),
    },
];

fn norm_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "query": {
                "type": "string",
                "description": "Nome, sigla ou número da norma federal (ex.: CPC/2015, LGPD, 13.709). Máximo 200 caracteres; nunca inclua dados pessoais."
            },
            "norm_type": {
                "type": "string",
                "enum": NORM_TYPES,
                "description": "Filtro opcional pelo tipo de norma"
            },
            "limit": {
                "type": "integer",
                "minimum": 1,
                "maximum": MAX_LIMIT,
                "description": "Quantidade máxima de resultados (padrão 5, máximo 10)"
            }
        },
        "required": ["query"]
    })
}

fn article_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "norm": {
                "type": "string",
                "description": "Sigla, número ou URN da norma federal (ex.: CPC/2015, LGPD, Lei 13.709/2018)"
            },
            "article": {
                "type": "string",
                "description": "Número do artigo (ex.: 219, Art. 18, 1.179)"
            },
            "paragraph": {
                "type": "string",
                "description": "Parágrafo opcional (ex.: § 1º, 2, único)"
            },
            "inciso": {
                "type": "string",
                "description": "Inciso opcional em algarismos romanos (ex.: I, II, IV)"
            },
            "alinea": {
                "type": "string",
                "description": "Alínea opcional (ex.: a, b)"
            }
        },
        "required": ["norm", "article"]
    })
}

async fn search(args: &Value) -> ToolResult {
    let query = str_arg(args, "query").ok_or_else(|| {
        error_output("Informe query (nome, sigla ou número da norma federal) para consultar o acervo oficial.")
    })?;
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err(error_output(
            "A consulta excede o limite de 200 caracteres. Informe apenas o nome, sigla ou número da norma.",
        )
        .into());
    }
    if contains_client_pii(&query) {
        return Err(error_output(QUERY_WITH_PII).into());
    }
    let norm_type = choice_arg(args, "norm_type", &NORM_TYPES, INVALID_NORM_TYPE)?;
    let limit = limit_arg(args, DEFAULT_LIMIT, MAX_LIMIT);

    match search_norms(&query, norm_type.as_deref(), limit).await {
        Ok(hits) => Ok(build_norm_search_output(hits)),
        Err(LegislationError::PiiInQuery) => Err(error_output(QUERY_WITH_PII).into()),
        Err(LegislationError::QueryTooLong(_)) => {
            Err(error_output("A consulta excede o limite de 200 caracteres.").into())
        }
        Err(err) => Err(laravel::Error::msg(err.to_string()).into()),
    }
}

async fn article(args: &Value) -> ToolResult {
    let norm = str_arg(args, "norm")
        .ok_or_else(|| error_output("Informe norm (sigla, URN ou número da lei, ex.: CPC/2015 ou Lei 13.709/2018)."))?;
    let article = str_arg(args, "article")
        .ok_or_else(|| error_output("Informe article (número do artigo, ex.: 219 ou Art. 18)."))?;
    let request = ReadArticleRequest {
        norm,
        article,
        paragraph: str_arg(args, "paragraph"),
        inciso: str_arg(args, "inciso"),
        alinea: str_arg(args, "alinea"),
    };
    check_article_request(&request)?;
    match read_article(&request).await {
        Ok(ReadArticleOutcome::Found(hit)) => Ok(build_article_found_output(*hit)),
        Ok(ReadArticleOutcome::NotFound { reason_pt_br }) => Ok(build_article_not_found_output(reason_pt_br)),
        Err(LegislationError::PiiInQuery) => Err(error_output(ARTICLE_WITH_PII).into()),
        Err(LegislationError::QueryTooLong(_)) => Err(error_output(ARTICLE_TOO_LONG).into()),
        Err(err) => Err(laravel::Error::msg(err.to_string()).into()),
    }
}

fn check_article_request(request: &ReadArticleRequest) -> Result<(), ToolStop> {
    let params = [
        Some(request.norm.as_str()),
        Some(request.article.as_str()),
        request.paragraph.as_deref(),
        request.inciso.as_deref(),
        request.alinea.as_deref(),
    ];
    for value in params.into_iter().flatten() {
        if value.chars().count() > MAX_QUERY_CHARS {
            return Err(error_output(ARTICLE_TOO_LONG).into());
        }
        if contains_client_pii(value) {
            return Err(error_output(ARTICLE_WITH_PII).into());
        }
    }
    Ok(())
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

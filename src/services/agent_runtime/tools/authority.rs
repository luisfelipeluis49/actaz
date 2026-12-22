//! Read-only agent tool `buscar_autoridade_juridica` (#215, ADR 0080).
//!
//! Queries the global official STF/STJ legal-authority corpus without ever accepting
//! or logging client personal data.

use crate::models::{COURTS, KINDS};
use crate::services::legal_authorities::{
    AuthoritySearchFilters, AuthoritySearchHit, MAX_QUERY_CHARS, search_authorities,
};

use super::*;

const DEFAULT_LIMIT: i64 = 5;
const MAX_LIMIT: i64 = 10;

pub(super) const TOOLS: &[ToolSpec] = &[ToolSpec {
    name: "buscar_autoridade_juridica",
    title: "Buscando súmulas e teses do STF e do STJ",
    description: "Consulta somente leitura no acervo oficial de súmulas, súmulas vinculantes, teses e temas repetitivos/repercussão geral do STF e STJ. Informe apenas o tema jurídico, súmula ou número do tema (nunca dados pessoais de clientes).",
    input_schema: search_schema,
    effect: ToolEffect::Read,
    permission: None,
    module: "autoridades",
    run: |_, args| Box::pin(search(args)),
}];

fn search_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "query": {
                "type": "string",
                "description": "Tema jurídico, súmula ou número do tema (apenas termos jurídicos, nunca dados pessoais de clientes)"
            },
            "court": {
                "type": "string",
                "enum": COURTS,
                "description": "Filtro opcional pelo tribunal superior"
            },
            "kind": {
                "type": "string",
                "enum": KINDS,
                "description": "Filtro opcional pelo tipo de enunciado"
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

async fn search(args: &Value) -> ToolResult {
    let query = str_arg(args, "query").ok_or_else(|| {
        error_output("Informe query (tema jurídico, súmula ou número de tema) para consultar o acervo oficial.")
    })?;
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err(error_output(
            "A consulta excede o limite de 500 caracteres. Resuma o tema jurídico ou informe o número da súmula.",
        )
        .into());
    }
    let invalid_kind = "Tipo inválido. Utilize sumula, sumula_vinculante, tese, tema_repetitivo ou repercussao_geral.";
    let filters = AuthoritySearchFilters {
        court: choice_arg(args, "court", &COURTS, "Tribunal inválido. Utilize STF ou STJ.")?,
        kind: choice_arg(args, "kind", &KINDS, invalid_kind)?,
        validity_status: None,
        limit: limit_arg(args, DEFAULT_LIMIT, MAX_LIMIT),
    };
    let hits = search_authorities(&query, &filters).await?;
    Ok(build_authority_output(hits))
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

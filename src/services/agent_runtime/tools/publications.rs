//! Publicações: court publications and intimations.

use crate::http::handlers::law::publications::{scope, show_path};
use crate::models::rag_chunk::SOURCE_PUBLICATION;
use crate::models::{Publication, PublicationPolicy};
use crate::services::agent_runtime::case_context::{open_case_ids, visible_case_titles};

use super::*;

const NEW_LIMIT: i64 = 10;

pub(super) const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "list_case_publications",
        title: "Consultando as publicações do processo",
        description: "Lista publicações/intimações recentes vinculadas ao processo.",
        input_schema: cases::case_id_schema,
        effect: ToolEffect::Read,
        permission: Some("law.publications.view"),
        module: "publicacoes",
        run: |ctx, args| Box::pin(case_publications(ctx, args)),
    },
    ToolSpec {
        name: "listar_publicacoes_novas",
        title: "Consultando as publicações novas",
        description: "Lista as publicações/intimações novas (aguardando triagem e ainda não abertas) dos processos \
                      visíveis ao usuário, das mais recentes para as mais antigas.",
        input_schema: new_publications_schema,
        effect: ToolEffect::Read,
        permission: Some("law.publications.view"),
        module: "publicacoes",
        run: |ctx, args| Box::pin(new_publications(ctx, args)),
    },
];

fn new_publications_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "limit": { "type": "integer", "description": "Máximo de publicações, de 1 a 10" }
        }
    })
}

async fn case_publications(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    let allowed = PublicationPolicy::view_any(ctx.user, ctx.firm_id).await;
    let denial = "Permissão law.publications.view necessária para consultar publicações.";
    let open_case = cases::require_open_case(ctx, args, allowed, denial).await?;
    let case_id = open_case.id;

    let publications = Publication::query()
        .filter(Publication::firm_id.eq(ctx.firm_id) & Publication::legal_case_id.eq(Some(case_id)))
        .order_by(Publication::availability_date.desc())
        .limit(20)
        .get()
        .await?;
    let mut citations = Vec::new();
    let mut items = Vec::new();
    for publication in publications {
        if !PublicationPolicy::view(ctx.user, &publication).await {
            continue;
        }
        let (citation, item) = publication_entry(&publication);
        citations.push(citation);
        items.push(item);
    }
    citations.push(cases::citation_of(open_case.id, &open_case.title));
    Ok(ToolExecutionOutput::for_case(
        json!({ "legal_case_id": case_id, "publications": items }),
        citations,
        case_id,
    ))
}

/// Listing is not reading: a publication stays "nova" until a person opens it in the Publicações module.
async fn new_publications(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    if !PublicationPolicy::view_any(ctx.user, ctx.firm_id).await {
        return Err(denied_output("Permissão law.publications.view necessária para consultar publicações.").into());
    }
    let limit = limit_arg(args, NEW_LIMIT, NEW_LIMIT).unsigned_abs();
    let new = scope(ctx.user.id, ctx.firm_id, "new");
    let unlinked = new.clone() & Publication::legal_case_id.is_null();
    let listed = new.clone() & Publication::legal_case_id.is_in(open_case_ids(ctx.user, ctx.firm_id));

    let total = Publication::query().filter(listed.clone()).count().await?;
    let unlinked = Publication::query().filter(unlinked).count().await?;
    let restricted = if ctx.unsealed_only {
        0
    } else {
        Publication::query()
            .filter(new)
            .count()
            .await?
            .saturating_sub(total + unlinked)
    };
    let publications = Publication::query()
        .filter(listed)
        .order_by(Publication::availability_date.desc())
        .order_by(Publication::id.desc())
        .limit(limit)
        .get()
        .await?;

    let mut output = new_publications_output(ctx, &publications).await?;
    output.result = json!({
        "total": total,
        "publications": output.result,
        "unlinked_count": unlinked,
        "restricted_count": restricted,
        "note": "unlinked_count são publicações sem processo vinculado e restricted_count são de processos restritos: \
                 as duas devem ser consultadas no módulo Publicações.",
    });
    Ok(output)
}

/// The list itself, with its citations and the records it touched.
async fn new_publications_output(
    ctx: &ToolContext<'_>,
    publications: &[Publication],
) -> laravel::Result<ToolExecutionOutput> {
    let case_ids: Vec<i64> = publications.iter().filter_map(|row| row.legal_case_id).collect();
    let case_titles = visible_case_titles(ctx.user, ctx.firm_id, Some(&case_ids)).await?;
    let mut output = ToolExecutionOutput::bare("ok", Value::Null);
    let mut items = Vec::with_capacity(publications.len());
    for publication in publications {
        let (citation, mut item) = publication_entry(publication);
        item["legal_case_id"] = json!(publication.legal_case_id);
        item["case_title"] = json!(publication.legal_case_id.and_then(|id| case_titles.get(&id)));
        item["cancelled"] = json!(publication.is_cancelled());
        items.push(item);
        output.citations.push(citation);
        output.touched_sources.push((
            SOURCE_PUBLICATION.to_string(),
            publication.id,
            publication.legal_case_id,
        ));
    }
    cases::append_case_citations(
        &mut output.citations,
        publications.iter().filter_map(|row| row.legal_case_id),
        &case_titles,
    );
    output.touched_case_ids = case_titles.into_keys().collect();
    output.result = Value::Array(items);
    Ok(output)
}

fn publication_entry(publication: &Publication) -> (ToolCitation, Value) {
    let ref_key = format!("publicacao:{}", publication.id);
    let citation = ToolCitation::internal(
        ref_key.clone(),
        "publicacao",
        publication.id,
        format!("Publicação #{} ({})", publication.id, publication.tribunal),
        show_path(publication.id),
    );
    let excerpt: String = publication.raw_text.chars().take(400).collect();
    let item = json!({
        "source_ref": ref_key,
        "id": publication.id,
        "tribunal": publication.tribunal,
        "communication_type": publication.communication_type,
        "document_type": publication.document_type,
        "availability_date": publication.availability_date.to_string(),
        "publication_date": publication.publication_date.map(|d| d.to_string()),
        "status": publication.status,
        "excerpt": excerpt,
    });
    (citation, item)
}

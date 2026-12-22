//! Modelos: the firm's clause playbook (ADR 0066).

use crate::models::{CLAUSE_CATEGORIES, DocumentTemplatePolicy};

use super::*;

const MAX_QUERY_CHARS: usize = 200;
const DEFAULT_LIMIT: i64 = 10;
const MAX_LIMIT: i64 = 15;

pub(super) const TOOLS: &[ToolSpec] = &[ToolSpec {
    name: "listar_clausulas_playbook",
    title: "Consultando as cláusulas do escritório",
    description: "Lista somente leitura das cláusulas ativas da biblioteca/playbook do escritório para revisão contratual.",
    input_schema: clauses_schema,
    effect: ToolEffect::Read,
    permission: Some("modelos.usar"),
    module: "modelos",
    run: |ctx, args| Box::pin(playbook_clauses(ctx, args)),
}];

fn clauses_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "query": {
                "type": "string",
                "description": "Termo opcional de busca em título, tags ou texto da cláusula (até 200 caracteres)"
            },
            "category": {
                "type": "string",
                "enum": CLAUSE_CATEGORIES,
                "description": "Filtro opcional pela categoria da cláusula"
            },
            "limit": {
                "type": "integer",
                "minimum": 1,
                "maximum": MAX_LIMIT,
                "description": "Quantidade máxima de cláusulas retornadas (padrão 10, máximo 15)"
            }
        }
    })
}

#[derive(laravel::db::FromRow)]
struct PlaybookClauseRow {
    id: i64,
    category: String,
    title: String,
    tags: String,
    applies_to: Option<String>,
    version_number: i32,
    body: String,
}

async fn playbook_clauses(ctx: &ToolContext<'_>, args: &Value) -> ToolResult {
    if !can_view_playbook(ctx.user, ctx.firm_id).await {
        return Err(denied_output(
            "Permissão modelos.usar ou modelos.gerir necessária para consultar cláusulas do playbook.",
        )
        .into());
    }
    let query = str_arg(args, "query").map(|query| query.to_lowercase());
    if query
        .as_ref()
        .is_some_and(|query| query.chars().count() > MAX_QUERY_CHARS)
    {
        return Err(error_output("A consulta de cláusulas excede o limite de 200 caracteres.").into());
    }
    let category = choice_arg(args, "category", &CLAUSE_CATEGORIES, "Categoria de cláusula inválida.")?;
    let limit = limit_arg(args, DEFAULT_LIMIT, MAX_LIMIT);

    let rows = load_playbook_clauses(ctx.firm_id, category.as_deref(), query.as_deref(), limit).await?;
    let (citations, items): (Vec<_>, Vec<_>) = rows.iter().map(clause_entry).unzip();
    Ok(ToolExecutionOutput::cited(
        json!({ "found": !items.is_empty(), "items": items }),
        citations,
    ))
}

async fn can_view_playbook(user: &User, firm_id: i64) -> bool {
    DocumentTemplatePolicy::manage(user, &firm_id).await || DocumentTemplatePolicy::generate(user, &firm_id).await
}

fn escape_like_pattern(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if matches!(ch, '!' | '%' | '_') {
            out.push('!');
        }
        out.push(ch);
    }
    out
}

async fn load_playbook_clauses(
    firm_id: i64,
    category: Option<&str>,
    query: Option<&str>,
    limit: i64,
) -> laravel::Result<Vec<PlaybookClauseRow>> {
    let like = query.map(|q| format!("%{}%", escape_like_pattern(q)));
    let like_ref = like.as_deref();
    laravel::db::query!(
        "SELECT c.id, c.category, c.title, c.tags, c.applies_to, v.version_number, v.body
         FROM document_clauses c
         INNER JOIN document_clause_versions v
           ON v.id = c.current_version_id AND v.firm_id = c.firm_id
         WHERE c.firm_id = {firm_id}
           AND c.active = TRUE
           AND ({category}::text IS NULL OR c.category = {category})
           AND (
               {like_ref}::text IS NULL
               OR c.title ILIKE {like_ref} ESCAPE '!'
               OR c.category ILIKE {like_ref} ESCAPE '!'
               OR c.tags ILIKE {like_ref} ESCAPE '!'
               OR COALESCE(c.applies_to, '') ILIKE {like_ref} ESCAPE '!'
               OR v.body ILIKE {like_ref} ESCAPE '!'
           )
         ORDER BY c.id DESC
         LIMIT {limit}"
    )
    .select_as::<PlaybookClauseRow>()
    .await
}

fn clause_entry(row: &PlaybookClauseRow) -> (ToolCitation, Value) {
    let ref_key = format!("clausula:{}", row.id);
    let citation = ToolCitation::internal(
        ref_key.clone(),
        "playbook_clause",
        row.id,
        format!("Cláusula #{}: {}", row.id, row.title),
        "/erp/juridico/modelos".to_string(),
    );
    let item = json!({
        "source_ref": ref_key,
        "id": row.id,
        "category": row.category,
        "title": row.title,
        "tags": row.tags,
        "applies_to": row.applies_to,
        "version_number": row.version_number,
        "body": row.body,
    });
    (citation, item)
}

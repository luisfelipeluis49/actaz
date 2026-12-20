//! Read-only firm-scoped workflow tools (#218):
//! - `listar_clausulas_playbook`: active firm playbook clauses (ADR 0066)
//! - `listar_solicitacoes_lgpd`: structured non-secret DSAR metadata (ADR 0063)

use crate::models::data_subject_request::REQUEST_STATUSES;
use crate::models::{CLAUSE_CATEGORIES, DataSubjectRequest, DataSubjectRequestPolicy, DocumentTemplatePolicy};

use super::*;

const MAX_PLAYBOOK_QUERY_CHARS: usize = 200;
const DEFAULT_PLAYBOOK_LIMIT: i64 = 10;
const MAX_PLAYBOOK_LIMIT: i64 = 15;
const DEFAULT_LGPD_LIMIT: i64 = 5;
const MAX_LGPD_LIMIT: i64 = 10;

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

pub(super) async fn execute_list_playbook_clauses(
    user: &User,
    firm_id: i64,
    call: &ToolCall,
) -> laravel::Result<ToolExecutionOutput> {
    if !can_view_playbook(user, firm_id).await {
        return Ok(denied_output(
            "Permissão modelos.usar ou modelos.gerir necessária para consultar cláusulas do playbook.",
        ));
    }
    let query = match parse_playbook_query(call) {
        Ok(value) => value,
        Err(msg) => return Ok(proposal_error(msg)),
    };
    let category = match parse_playbook_category(call) {
        Ok(value) => value,
        Err(msg) => return Ok(proposal_error(msg)),
    };
    let limit = parse_clamped_limit(call, DEFAULT_PLAYBOOK_LIMIT, MAX_PLAYBOOK_LIMIT);

    let rows = load_playbook_clauses(firm_id, category.as_deref(), query.as_deref(), limit).await?;
    Ok(build_playbook_output(rows))
}

async fn can_view_playbook(user: &User, firm_id: i64) -> bool {
    DocumentTemplatePolicy::manage(user, &firm_id).await || DocumentTemplatePolicy::generate(user, &firm_id).await
}

fn parse_playbook_query(call: &ToolCall) -> Result<Option<String>, &'static str> {
    let Some(raw) = str_arg(call, "query") else {
        return Ok(None);
    };
    if raw.chars().count() > MAX_PLAYBOOK_QUERY_CHARS {
        return Err("A consulta de cláusulas excede o limite de 200 caracteres.");
    }
    Ok(Some(raw.to_lowercase()))
}

fn parse_playbook_category(call: &ToolCall) -> Result<Option<String>, &'static str> {
    let Some(raw) = str_arg(call, "category") else {
        return Ok(None);
    };
    let lower = raw.to_ascii_lowercase();
    if CLAUSE_CATEGORIES.contains(&lower.as_str()) {
        Ok(Some(lower))
    } else {
        Err("Categoria de cláusula inválida.")
    }
}

fn parse_clamped_limit(call: &ToolCall, default: i64, max: i64) -> i64 {
    call.arguments
        .get("limit")
        .and_then(|v| v.as_i64())
        .map(|n| n.clamp(1, max))
        .unwrap_or(default)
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

fn build_playbook_output(rows: Vec<PlaybookClauseRow>) -> ToolExecutionOutput {
    let mut citations = Vec::with_capacity(rows.len());
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        let (citation, item) = clause_entry(row);
        citations.push(citation);
        items.push(item);
    }
    ToolExecutionOutput {
        outcome: "ok",
        result: json!({ "found": !items.is_empty(), "items": items }),
        citations,
        touched_case_ids: Vec::new(),
        touched_sources: Vec::new(),
    }
}

pub(super) async fn execute_list_lgpd_requests(
    user: &User,
    firm_id: i64,
    call: &ToolCall,
) -> laravel::Result<ToolExecutionOutput> {
    if !DataSubjectRequestPolicy::view_any(user, firm_id).await {
        return Ok(denied_output(
            "Permissão lgpd.gerir necessária para consultar solicitações de titulares (LGPD).",
        ));
    }
    let request_id = match parse_lgpd_request_id(call) {
        Ok(value) => value,
        Err(msg) => return Ok(proposal_error(msg)),
    };
    let status = match parse_lgpd_status(call) {
        Ok(value) => value,
        Err(msg) => return Ok(proposal_error(msg)),
    };
    let limit = parse_clamped_limit(call, DEFAULT_LGPD_LIMIT, MAX_LGPD_LIMIT);
    let rows = load_lgpd_requests(firm_id, request_id, status.as_deref(), limit).await?;
    Ok(build_lgpd_output(rows))
}

fn parse_lgpd_request_id(call: &ToolCall) -> Result<Option<i64>, &'static str> {
    let Some(value) = call.arguments.get("request_id") else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    match value.as_i64() {
        Some(id) if id > 0 => Ok(Some(id)),
        _ => Err("Informe um identificador numérico válido para a solicitação LGPD."),
    }
}

fn parse_lgpd_status(call: &ToolCall) -> Result<Option<String>, &'static str> {
    let Some(raw) = str_arg(call, "status") else {
        return Ok(None);
    };
    let lower = raw.to_ascii_lowercase();
    if REQUEST_STATUSES.contains(&lower.as_str()) {
        Ok(Some(lower))
    } else {
        Err("Status de solicitação LGPD inválido.")
    }
}

async fn load_lgpd_requests(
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

fn lgpd_legal_basis_note(request_type: &str) -> &'static str {
    match request_type.trim() {
        "confirmacao" | "acesso" => "Art. 18, I e II, e Art. 19, II, da LGPD (Lei nº 13.709/2018)",
        "correcao" => "Art. 18, III, da LGPD (Lei nº 13.709/2018)",
        "anonimizacao" | "bloqueio" | "eliminacao" => "Art. 18, IV e VI, da LGPD (Lei nº 13.709/2018)",
        "portabilidade" => "Art. 18, V, da LGPD (Lei nº 13.709/2018)",
        "revogacao_consentimento" => "Art. 18, IX, e Art. 8º, § 5º, da LGPD (Lei nº 13.709/2018)",
        _ => "Art. 18 da LGPD (Lei nº 13.709/2018) — verificar inciso específico na revisão jurídica",
    }
}

fn lgpd_request_entry(row: &DataSubjectRequest) -> (ToolCitation, Value) {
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
        "legal_basis_note": lgpd_legal_basis_note(&row.request_type),
    });
    (citation, item)
}

fn build_lgpd_output(rows: Vec<DataSubjectRequest>) -> ToolExecutionOutput {
    let mut citations = Vec::with_capacity(rows.len());
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        let (citation, item) = lgpd_request_entry(row);
        citations.push(citation);
        items.push(item);
    }
    ToolExecutionOutput {
        outcome: "ok",
        result: json!({
            "found": !items.is_empty(),
            "items": items,
        }),
        citations,
        touched_case_ids: Vec::new(),
        touched_sources: Vec::new(),
    }
}

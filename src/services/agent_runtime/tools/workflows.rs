//! Read-only firm-scoped workflow tools (#218):
//! - `listar_clausulas_playbook`: active firm playbook clauses (ADR 0066)
//! - `listar_solicitacoes_lgpd`: structured non-secret DSAR metadata (ADR 0063)

use crate::models::data_subject_request::REQUEST_STATUSES;
use crate::models::{
    CLAUSE_CATEGORIES, DataSubjectRequest, DataSubjectRequestPolicy, DocumentClause, DocumentClauseVersion,
    DocumentTemplatePolicy,
};

use super::*;

const MAX_PLAYBOOK_QUERY_CHARS: usize = 200;
const DEFAULT_PLAYBOOK_LIMIT: usize = 10;
const MAX_PLAYBOOK_LIMIT: usize = 15;
const DEFAULT_LGPD_LIMIT: i64 = 5;
const MAX_LGPD_LIMIT: i64 = 10;
const LGPD_LEGAL_BASIS_NOTE: &str = "Art. 18 e Art. 19, II, da LGPD (Lei nº 13.709/2018)";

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
    let limit = parse_clamped_limit(call, DEFAULT_PLAYBOOK_LIMIT as i64, MAX_PLAYBOOK_LIMIT as i64) as usize;

    let clauses = load_active_clauses(firm_id, category.as_deref()).await?;
    build_playbook_output(firm_id, clauses, query.as_deref(), limit).await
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

async fn load_active_clauses(firm_id: i64, category: Option<&str>) -> laravel::Result<Vec<DocumentClause>> {
    let base = DocumentClause::query().filter(DocumentClause::firm_id.eq(firm_id) & DocumentClause::active.eq(true));
    let filtered = match category {
        Some(cat) => base.filter(DocumentClause::category.eq(cat.to_string())),
        None => base,
    };
    filtered.order_by(DocumentClause::id.desc()).limit(200).get().await
}

async fn load_clause_version(firm_id: i64, clause: &DocumentClause) -> laravel::Result<Option<DocumentClauseVersion>> {
    let Some(version_id) = clause.current_version_id else {
        return Ok(None);
    };
    DocumentClauseVersion::query()
        .filter(DocumentClauseVersion::firm_id.eq(firm_id) & DocumentClauseVersion::id.eq(version_id))
        .first()
        .await
}

fn clause_matches_query(clause: &DocumentClause, version: &DocumentClauseVersion, needle: &str) -> bool {
    clause.title.to_lowercase().contains(needle)
        || clause.tags.to_lowercase().contains(needle)
        || clause
            .applies_to
            .as_deref()
            .is_some_and(|v| v.to_lowercase().contains(needle))
        || version.body.to_lowercase().contains(needle)
}

fn clause_entry(clause: &DocumentClause, version: &DocumentClauseVersion) -> (ToolCitation, Value) {
    let ref_key = format!("clausula:{}", clause.id);
    let citation = ToolCitation::internal(
        ref_key.clone(),
        "playbook_clause",
        clause.id,
        format!("Cláusula #{}: {}", clause.id, clause.title),
        "/erp/juridico/modelos".to_string(),
    );
    let item = json!({
        "source_ref": ref_key,
        "id": clause.id,
        "category": clause.category,
        "title": clause.title,
        "tags": clause.tags,
        "applies_to": clause.applies_to,
        "version_number": version.version_number,
        "body": version.body,
    });
    (citation, item)
}

async fn build_playbook_output(
    firm_id: i64,
    clauses: Vec<DocumentClause>,
    query: Option<&str>,
    limit: usize,
) -> laravel::Result<ToolExecutionOutput> {
    let mut citations = Vec::new();
    let mut items = Vec::new();
    for clause in clauses {
        if items.len() >= limit {
            break;
        }
        let Some(version) = load_clause_version(firm_id, &clause).await? else {
            continue;
        };
        if query.is_some_and(|needle| !clause_matches_query(&clause, &version, needle)) {
            continue;
        }
        let (citation, item) = clause_entry(&clause, &version);
        citations.push(citation);
        items.push(item);
    }
    Ok(ToolExecutionOutput {
        outcome: "ok",
        result: json!({ "found": !items.is_empty(), "items": items }),
        citations,
        touched_case_ids: Vec::new(),
        touched_sources: Vec::new(),
    })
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
    let request_id = call.arguments.get("request_id").and_then(|v| v.as_i64());
    let status = match parse_lgpd_status(call) {
        Ok(value) => value,
        Err(msg) => return Ok(proposal_error(msg)),
    };
    let limit = parse_clamped_limit(call, DEFAULT_LGPD_LIMIT, MAX_LGPD_LIMIT);
    let rows = load_lgpd_requests(firm_id, request_id, status.as_deref(), limit).await?;
    Ok(build_lgpd_output(rows))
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
        "legal_basis_note": LGPD_LEGAL_BASIS_NOTE,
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

use std::sync::Arc;

use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::{Contact, Deadline, Hearing, LegalCase};
use crate::services::deadline_listing::open_first;
use crate::services::public_api::{AuthenticatedToken, MCP_READ_SCOPE};

/// The most rows of one answer.
const LISTED: u64 = 100;

fn auth_token(request: &Request) -> laravel::Result<Arc<AuthenticatedToken>> {
    request
        .extension::<Arc<AuthenticatedToken>>()
        .cloned()
        .ok_or_else(|| laravel::abort(401))
}

fn require_scope(auth: &AuthenticatedToken, scope: &str) -> laravel::Result<()> {
    if !auth.has_scope(scope) {
        return Err(laravel::abort(403));
    }
    Ok(())
}

pub async fn me(request: Request) -> laravel::Result<Json<Value>> {
    let auth = auth_token(&request)?;
    if !auth.token_scopes.iter().any(|scope| scope != MCP_READ_SCOPE) {
        return Err(laravel::abort(403));
    }
    Ok(Json(json!({
        "firm_id": auth.firm_id,
        "user_id": auth.user_id,
        "scopes": auth.effective_scopes,
    })))
}

pub async fn cases_index(request: Request) -> laravel::Result<Json<Value>> {
    let auth = auth_token(&request)?;
    require_scope(&auth, "cases:read")?;

    let cases = LegalCase::query()
        .filter(LegalCase::is_sealed.eq(false) & LegalCase::visible_to(auth.user_id, auth.firm_id))
        .order_by(LegalCase::id.desc())
        .limit(LISTED)
        .get()
        .await?;

    let data: Vec<Value> = cases.iter().map(case_payload).collect();
    Ok(Json(json!({ "data": data })))
}

pub async fn cases_show(Params(id): Params<i64>, request: Request) -> laravel::Result<Json<Value>> {
    let auth = auth_token(&request)?;
    require_scope(&auth, "cases:read")?;

    let legal_case = LegalCase::query()
        .filter(
            LegalCase::id.eq(id) & LegalCase::is_sealed.eq(false) & LegalCase::visible_to(auth.user_id, auth.firm_id),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    Ok(Json(json!({ "data": case_payload(&legal_case) })))
}

/// The open deadlines first, the nearest fatal date on top, then the closed ones, the latest first. `meta` says how many
/// there are, so nobody takes a cut list for all of them.
pub async fn deadlines_index(request: Request) -> laravel::Result<Json<Value>> {
    let auth = auth_token(&request)?;
    require_scope(&auth, "deadlines:read")?;

    let unsealed_visible_case_ids = LegalCase::query()
        .filter(LegalCase::is_sealed.eq(false) & LegalCase::visible_to(auth.user_id, auth.firm_id))
        .select_column(LegalCase::id);

    let scope = Deadline::firm_id.eq(auth.firm_id) & Deadline::legal_case_id.is_in(unsealed_visible_case_ids);
    let listed = open_first(scope, LISTED).await?;

    let data: Vec<Value> = listed.deadlines.iter().map(deadline_payload).collect();
    let meta = json!({ "total": listed.total, "limit": LISTED, "truncated": listed.truncated() });
    Ok(Json(json!({ "data": data, "meta": meta })))
}

pub async fn hearings_index(request: Request) -> laravel::Result<Json<Value>> {
    let auth = auth_token(&request)?;
    require_scope(&auth, "hearings:read")?;

    let unsealed_visible_case_ids = LegalCase::query()
        .filter(LegalCase::is_sealed.eq(false) & LegalCase::visible_to(auth.user_id, auth.firm_id))
        .select_column(LegalCase::id);

    let hearings = Hearing::query()
        .filter(Hearing::firm_id.eq(auth.firm_id) & Hearing::legal_case_id.is_in(unsealed_visible_case_ids))
        .order_by(Hearing::starts_at.asc())
        .order_by(Hearing::id.asc())
        .limit(LISTED)
        .get()
        .await?;

    let data: Vec<Value> = hearings.iter().map(hearing_payload).collect();
    Ok(Json(json!({ "data": data })))
}

pub async fn contacts_index(request: Request) -> laravel::Result<Json<Value>> {
    let auth = auth_token(&request)?;
    require_scope(&auth, "contacts:read")?;

    let contacts = Contact::query()
        .filter(Contact::firm_id.eq(auth.firm_id) & Contact::anonymized_at.is_null())
        .order_by(Contact::id.desc())
        .limit(LISTED)
        .get()
        .await?;

    let data: Vec<Value> = contacts.iter().map(contact_payload).collect();
    Ok(Json(json!({ "data": data })))
}

fn case_payload(c: &LegalCase) -> Value {
    json!({
        "id": c.id,
        "case_number": c.case_number,
        "title": c.title,
        "status": c.status,
        "case_type": c.case_type,
        "practice_area": c.practice_area,
        "court": c.court,
        "opened_on": c.opened_on.map(|d| d.to_string()),
        "closed_on": c.closed_on.map(|d| d.to_string()),
        "created_at": c.created_at.as_second(),
        "updated_at": c.updated_at.as_second(),
    })
}

fn deadline_payload(d: &Deadline) -> Value {
    json!({
        "id": d.id,
        "legal_case_id": d.legal_case_id,
        "kind": d.kind,
        "title": d.title,
        "soft_deadline": d.soft_deadline.to_string(),
        "fatal_deadline": d.fatal_deadline.to_string(),
        "completed_at": d.completed_at.map(|t| t.as_second()),
        "cancelled_at": d.cancelled_at.map(|t| t.as_second()),
        "created_at": d.created_at.as_second(),
        "updated_at": d.updated_at.as_second(),
    })
}

fn hearing_payload(h: &Hearing) -> Value {
    json!({
        "id": h.id,
        "legal_case_id": h.legal_case_id,
        "hearing_type": h.hearing_type,
        "mode": h.mode,
        "status": h.status,
        "starts_at": h.starts_at.as_second(),
        "ends_at": h.ends_at.map(|t| t.as_second()),
        "created_at": h.created_at.as_second(),
        "updated_at": h.updated_at.as_second(),
    })
}

fn contact_payload(c: &Contact) -> Value {
    json!({
        "id": c.id,
        "contact_type": c.contact_type,
        "is_company": c.is_company,
        "status": c.status,
        "source": c.source,
        "name": c.name,
        "created_at": c.created_at.as_second(),
        "updated_at": c.updated_at.as_second(),
    })
}

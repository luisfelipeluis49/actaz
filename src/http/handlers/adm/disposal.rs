use laravel::auth::Authenticated;
use laravel::db::{self, FromRow};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{User, VaultDisposalRequest, VaultDisposalTerm, VaultDocumentPolicy};
use crate::services::{ged, retention};
use crate::support::lenient_encrypted::shown;
use crate::support::pseudonym::readable_name;

const PATH: &str = "/adm/eliminacao-documentos";

#[derive(Serialize)]
struct DisposalRequestItemView {
    document_id: i64,
    sha256: String,
}

#[derive(Serialize)]
struct DisposalRequestView {
    id: i64,
    status: String,
    reason: String,
    requested_by_name: Option<String>,
    decided_by_name: Option<String>,
    decision_note: Option<String>,
    decided_at: Option<laravel::time::Timestamp>,
    revision: i64,
    can_decide: bool,
    created_at: laravel::time::Timestamp,
    items: Vec<DisposalRequestItemView>,
}

#[derive(Serialize)]
struct DisposalTermView {
    id: i64,
    disposal_request_id: i64,
    requested_by_name: Option<String>,
    approved_by_name: Option<String>,
    reason: String,
    items: serde_json::Value,
    disposed_at: laravel::time::Timestamp,
}

async fn load_request_items(firm_id: i64, request_id: i64) -> laravel::Result<Vec<DisposalRequestItemView>> {
    #[derive(FromRow)]
    struct ReqItem {
        document_id: i64,
        sha256: String,
    }
    let items = db::query!(
        "SELECT document_id, sha256 FROM vault_disposal_request_items
         WHERE firm_id = {firm_id} AND disposal_request_id = {request_id}
         ORDER BY document_id ASC"
    )
    .select_as::<ReqItem>()
    .await?
    .into_iter()
    .map(|i| DisposalRequestItemView {
        document_id: i.document_id,
        sha256: i.sha256,
    })
    .collect();
    Ok(items)
}

async fn load_disposal_requests(firm_id: i64, user_id: i64) -> laravel::Result<Vec<DisposalRequestView>> {
    let requests_raw = VaultDisposalRequest::query()
        .filter(VaultDisposalRequest::firm_id.eq(firm_id))
        .order_by(VaultDisposalRequest::id.desc())
        .limit(50)
        .get()
        .await?;
    let mut requests = Vec::with_capacity(requests_raw.len());
    for req in requests_raw {
        let items = load_request_items(firm_id, req.id).await?;
        let requested_by_name = resolve_actor(firm_id, req.requested_by_id, req.requested_by_pseudonym).await?;
        let decided_by_name = resolve_actor(firm_id, req.decided_by_id, req.decided_by_pseudonym).await?;
        let can_decide = req.status == "pending" && req.requested_by_id != Some(user_id);
        requests.push(DisposalRequestView {
            id: req.id,
            status: req.status,
            reason: shown(&req.reason_encrypted, "vault_disposal_requests", req.id),
            requested_by_name,
            decided_by_name,
            decision_note: req.decision_note_encrypted.shown("vault_disposal_requests", req.id),
            decided_at: req.decided_at,
            revision: req.revision,
            can_decide,
            created_at: req.created_at,
            items,
        });
    }
    Ok(requests)
}

async fn load_disposal_terms(firm_id: i64) -> laravel::Result<Vec<DisposalTermView>> {
    let terms_raw = VaultDisposalTerm::query()
        .filter(VaultDisposalTerm::firm_id.eq(firm_id))
        .order_by(VaultDisposalTerm::id.desc())
        .limit(50)
        .get()
        .await?;
    let mut terms = Vec::with_capacity(terms_raw.len());
    for term in terms_raw {
        let requested_by_name = resolve_actor(firm_id, term.requested_by_id, term.requested_by_pseudonym).await?;
        let approved_by_name = resolve_actor(firm_id, term.approved_by_id, term.approved_by_pseudonym).await?;
        terms.push(DisposalTermView {
            id: term.id,
            disposal_request_id: term.disposal_request_id,
            requested_by_name,
            approved_by_name,
            reason: shown(&term.reason_encrypted, "vault_disposal_terms", term.id),
            items: term.items_json,
            disposed_at: term.disposed_at,
        });
    }
    Ok(terms)
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::dispose, &ctx.firm.id).await?;
    let today = retention::today()?;
    let due_documents = Box::pin(ged::list_due_documents(ctx.firm.id, &user, today)).await?;
    let policies = ged::firm_policies(ctx.firm.id).await?;

    let requests = load_disposal_requests(ctx.firm.id, user.id).await?;
    let terms = load_disposal_terms(ctx.firm.id).await?;

    Ok(inertia::render(
        "Erp/Adm/DocumentDisposal",
        props! {
            firm => ctx.firm,
            due_documents => due_documents,
            requests => requests,
            terms => terms,
            policies => policies,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateRetentionPolicyInput {
    #[validate(required, max_length(40))]
    pub document_kind: String,
    pub retention_years: i32,
}

pub async fn update_policy(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<UpdateRetentionPolicyInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::dispose, &ctx.firm.id).await?;
    ged::upsert_retention_policy(ctx.firm.id, user.id, &input.document_kind, input.retention_years).await?;
    Ok(Redirect::to(PATH).with("status", "Prazo de retenção da categoria atualizado."))
}

#[laravel::input]
#[validate(authenticated)]
pub struct RequestDisposalInput {
    #[validate(required)]
    pub document_ids: Vec<i64>,
    #[validate(required, max_length(500))]
    pub reason: String,
}

pub async fn store_request(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<RequestDisposalInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::dispose, &ctx.firm.id).await?;
    let request_id = Box::pin(ged::request_disposal(
        ctx.firm.id,
        user.id,
        &input.document_ids,
        &input.reason,
    ))
    .await?;
    Ok(Redirect::to(PATH).with(
        "status",
        format!("Solicitação de eliminação #{request_id} registrada para aprovação."),
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct DecideDisposalInput {
    pub expected_revision: i64,
    #[validate(max_length(500))]
    pub decision_note: Option<String>,
}

pub async fn approve(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<DecideDisposalInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::dispose, &ctx.firm.id).await?;
    let term_id = Box::pin(ged::approve_disposal(
        ctx.firm.id,
        id,
        user.id,
        input.expected_revision,
        input.decision_note.as_deref(),
    ))
    .await?;
    Ok(Redirect::to(PATH).with(
        "status",
        format!("Eliminação aprovada e executada. Termo #{term_id} gravado."),
    ))
}

pub async fn reject(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<DecideDisposalInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::dispose, &ctx.firm.id).await?;
    Box::pin(ged::reject_disposal(
        ctx.firm.id,
        id,
        user.id,
        input.expected_revision,
        input.decision_note.as_deref(),
    ))
    .await?;
    Ok(Redirect::to(PATH).with("status", "Solicitação de eliminação recusada."))
}

async fn resolve_actor(
    firm_id: i64,
    user_id: Option<i64>,
    pseudonym: Option<String>,
) -> laravel::Result<Option<String>> {
    if let Some(uid) = user_id {
        let name = db::query!(
            "SELECT u.name FROM users u JOIN firm_user fu ON fu.user_id = u.id WHERE fu.firm_id = {firm_id} AND u.id = {uid}"
        )
        .scalar::<String>()
        .await?;
        if name.is_some() {
            return Ok(name);
        }
    }
    Ok(pseudonym.as_deref().map(readable_name))
}

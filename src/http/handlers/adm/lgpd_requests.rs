use laravel::auth::Authenticated;
use laravel::db::{self, FromRow};
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil::Date;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{DataSubjectRequest, DataSubjectRequestEvent, DataSubjectRequestPolicy, User};
use crate::services::{lgpd_requests, retention};

const ADM_LGPD_PATH: &str = "/adm/lgpd";

#[derive(FromRow, Serialize)]
struct RequestListRow {
    id: i64,
    contact_id: Option<i64>,
    contact_name: Option<String>,
    request_type: String,
    channel: String,
    received_on: Date,
    due_on: Date,
    status: String,
    export_status: Option<String>,
    is_overdue: bool,
    simplified_replied_at: Option<i64>,
    revision: i64,
}

#[derive(FromRow, Serialize)]
struct ContactOption {
    id: i64,
    name: String,
    email: Option<String>,
    contact_type: String,
}

#[derive(Serialize)]
struct EventView {
    id: i64,
    actor_user_id: Option<i64>,
    actor_kind: String,
    event_type: String,
    from_status: Option<String>,
    to_status: Option<String>,
    summary: Option<String>,
    created_at: i64,
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreLgpdRequestInput {
    #[validate(required.message("Selecione o titular dos dados."))]
    pub contact_id: i64,
    #[validate(required)]
    pub request_type: String,
    #[validate(required)]
    pub channel: String,
    pub received_on: Option<Date>,
    pub simplified_immediate: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct VerifyIdentityInput {
    #[validate(required)]
    pub expected_revision: i64,
    #[validate(required, max_length(500))]
    pub method: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateStatusInput {
    #[validate(required)]
    pub expected_revision: i64,
    #[validate(required)]
    pub status: String,
    pub reason: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RevisionInput {
    #[validate(required)]
    pub expected_revision: i64,
}

#[laravel::input]
#[validate(authenticated)]
pub struct DeletionDecisionInput {
    #[validate(required)]
    pub expected_revision: i64,
    #[validate(required)]
    pub status: String,
    pub reason: Option<String>,
    pub response_text: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CorrectionInput {
    #[validate(required)]
    pub expected_revision: i64,
    pub name: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub note: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ResponseInput {
    #[validate(required)]
    pub expected_revision: i64,
    #[validate(required)]
    pub response_text: String,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DataSubjectRequestPolicy::view_any, ctx.firm.id).await?;

    let today = retention::today()?;
    let requests = db::query!(
        "SELECT r.id, r.contact_id, c.name AS contact_name, r.request_type, r.channel,
                r.received_on, r.due_on, r.status, r.export_status,
                (r.due_on < {today} AND r.status IN ('recebida', 'identidade_pendente', 'em_analise')) AS is_overdue,
                EXTRACT(EPOCH FROM r.simplified_replied_at)::bigint AS simplified_replied_at,
                r.revision
         FROM data_subject_requests r
         LEFT JOIN contacts c ON c.firm_id = r.firm_id AND c.id = r.contact_id
         WHERE r.firm_id = {ctx.firm.id}
         ORDER BY
            CASE WHEN r.status IN ('recebida', 'identidade_pendente', 'em_analise') THEN 0 ELSE 1 END,
            r.due_on ASC,
            r.id DESC"
    )
    .select_as::<RequestListRow>()
    .await?;

    let contacts = load_contact_options(ctx.firm.id).await?;

    Ok(inertia::render(
        "Erp/Adm/LgpdRequests",
        props! {
            firm => ctx.firm,
            requests,
            contacts,
            today,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn load_contact_options(firm_id: i64) -> laravel::Result<Vec<ContactOption>> {
    let contacts = db::query!(
        "SELECT id, name, email, contact_type
         FROM contacts
         WHERE firm_id = {firm_id} AND anonymized_at IS NULL
         ORDER BY name ASC
         LIMIT 200"
    )
    .select_as::<ContactOption>()
    .await?;
    Ok(contacts)
}

async fn load_request_contact(firm_id: i64, contact_id: Option<i64>) -> laravel::Result<Option<ContactOption>> {
    let Some(cid) = contact_id else {
        return Ok(None);
    };
    let contact = db::query!(
        "SELECT id, name, email, contact_type
         FROM contacts
         WHERE firm_id = {firm_id} AND id = {cid}"
    )
    .select_one_as::<ContactOption>()
    .await?;
    Ok(contact)
}

async fn load_request_events(firm_id: i64, request_id: i64) -> laravel::Result<Vec<EventView>> {
    let events = DataSubjectRequestEvent::query()
        .filter(DataSubjectRequestEvent::firm_id.eq(firm_id) & DataSubjectRequestEvent::request_id.eq(request_id))
        .order_by(DataSubjectRequestEvent::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|ev| EventView {
            id: ev.id,
            actor_user_id: ev.actor_user_id,
            actor_kind: ev.actor_kind,
            event_type: ev.event_type,
            from_status: ev.from_status,
            to_status: ev.to_status,
            summary: ev.summary_encrypted.map(|s| s.as_str().to_string()),
            created_at: ev.created_at.as_second(),
        })
        .collect::<Vec<_>>();
    Ok(events)
}

/// Serialises the request for the detail page; `response_text` and `reason` are resolved by the caller.
fn build_request_view(
    req: &DataSubjectRequest,
    reason: Option<String>,
    response_text: String,
    is_overdue: bool,
    can_decide_deletion: bool,
) -> serde_json::Value {
    serde_json::json!({
        "id": req.id,
        "contact_id": req.contact_id,
        "request_type": req.request_type,
        "channel": req.channel,
        "received_on": req.received_on,
        "due_on": req.due_on,
        "simplified_replied_at": req.simplified_replied_at.map(|t| t.as_second()),
        "status": req.status,
        "is_overdue": is_overdue,
        "identity_verified_at": req.identity_verified_at.map(|t| t.as_second()),
        "identity_verification_method": req.identity_verification_method_encrypted.as_ref().map(|m| m.as_str().to_string()),
        "decision_reason": reason,
        "response_text": response_text,
        "response_sent_at": req.response_sent_at.map(|t| t.as_second()),
        "response_channel": req.response_channel,
        "export_status": req.export_status,
        "export_expires_at": req.export_expires_at.map(|t| t.as_second()),
        "export_error_code": req.export_error_code,
        "correction_task_id": req.correction_task_id,
        "revision": req.revision,
        "can_decide_deletion": can_decide_deletion,
    })
}

async fn load_request(firm_id: i64, id: i64) -> laravel::Result<DataSubjectRequest> {
    DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(firm_id) & DataSubjectRequest::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// The decision reason and the response text shown to the subject (the stored text, or the default template).
fn resolve_response_text(req: &DataSubjectRequest) -> (Option<String>, String) {
    let reason = req.decision_reason_encrypted.as_ref().map(|r| r.as_str().to_string());
    let response_text = req
        .response_text_encrypted
        .as_ref()
        .map(|r| r.as_str().to_string())
        .unwrap_or_else(|| lgpd_requests::default_response_template(&req.request_type, &req.status, reason.as_deref()));
    (reason, response_text)
}

pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let req = load_request(ctx.firm.id, id).await?;
    user.authorize(DataSubjectRequestPolicy::view, &req).await?;

    let today = retention::today()?;
    let contact = load_request_contact(ctx.firm.id, req.contact_id).await?;
    let events = load_request_events(ctx.firm.id, req.id).await?;
    let deletion_preview = if req.is_deletion_type()
        && let Some(cid) = req.contact_id
    {
        Some(lgpd_requests::deletion::preview_deletion_decision(ctx.firm.id, cid).await?)
    } else {
        None
    };

    let (reason, response_text) = resolve_response_text(&req);

    let request_view = build_request_view(
        &req,
        reason,
        response_text,
        req.due_on < today && req.is_open(),
        req.created_by_user_id != Some(user.id),
    );

    Ok(inertia::render(
        "Erp/Adm/LgpdRequestShow",
        props! {
            firm => ctx.firm,
            request => request_view,
            contact,
            events,
            deletion_preview,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<StoreLgpdRequestInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DataSubjectRequestPolicy::create, ctx.firm.id).await?;

    let req = lgpd_requests::create_staff_request(
        ctx.firm.id,
        input.contact_id,
        &input.request_type,
        &input.channel,
        input.received_on,
        input.simplified_immediate.unwrap_or(false),
        user.id,
    )
    .await?;

    Ok(Redirect::to(format!("{ADM_LGPD_PATH}/{}", req.id)).with(
        "status",
        "Solicitação LGPD registrada. Realize a verificação de identidade.",
    ))
}

pub async fn verify_identity(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<VerifyIdentityInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let req = DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(ctx.firm.id) & DataSubjectRequest::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    user.authorize(DataSubjectRequestPolicy::manage, &req).await?;

    lgpd_requests::verify_identity(ctx.firm.id, id, user.id, input.expected_revision, &input.method).await?;

    Ok(Redirect::to(format!("{ADM_LGPD_PATH}/{id}")).with("status", "Identidade do titular verificada."))
}

pub async fn update_status(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<UpdateStatusInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let req = DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(ctx.firm.id) & DataSubjectRequest::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    user.authorize(DataSubjectRequestPolicy::manage, &req).await?;

    lgpd_requests::update_status(
        ctx.firm.id,
        id,
        user.id,
        input.expected_revision,
        &input.status,
        input.reason.as_deref(),
    )
    .await?;

    Ok(Redirect::to(format!("{ADM_LGPD_PATH}/{id}")).with("status", "Status atualizado."))
}

pub async fn enqueue_export(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<RevisionInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let req = DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(ctx.firm.id) & DataSubjectRequest::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    user.authorize(DataSubjectRequestPolicy::manage, &req).await?;

    lgpd_requests::enqueue_export(ctx.firm.id, id, user.id, input.expected_revision).await?;

    Ok(Redirect::to(format!("{ADM_LGPD_PATH}/{id}")).with("status", "Geração do pacote de exportação iniciada."))
}

pub async fn download_export(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let req = DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(ctx.firm.id) & DataSubjectRequest::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    user.authorize(DataSubjectRequestPolicy::view, &req).await?;

    let bytes = lgpd_requests::download_export(ctx.firm.id, id, "staff", Some(user.id)).await?;
    let filename = format!("dados-titular-lgpd-{id}.zip");
    Ok(Download::new(&filename, bytes)
        .content_type("application/zip")
        .with_headers([
            ("content-disposition", format!("attachment; filename=\"{filename}\"")),
            ("x-content-type-options", "nosniff".to_owned()),
            ("cache-control", "private, no-store".to_owned()),
        ])
        .into_response())
}

pub async fn decide_deletion(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<DeletionDecisionInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let req = DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(ctx.firm.id) & DataSubjectRequest::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    user.authorize(DataSubjectRequestPolicy::manage, &req).await?;

    lgpd_requests::deletion::execute_deletion_decision(
        ctx.firm.id,
        id,
        user.id,
        input.expected_revision,
        &input.status,
        input.reason.as_deref().unwrap_or(""),
        input.response_text.as_deref(),
    )
    .await?;

    Ok(Redirect::to(format!("{ADM_LGPD_PATH}/{id}")).with("status", "Decisão de eliminação registrada."))
}

pub async fn record_correction(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<CorrectionInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let req = DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(ctx.firm.id) & DataSubjectRequest::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    user.authorize(DataSubjectRequestPolicy::manage, &req).await?;

    lgpd_requests::record_correction(
        ctx.firm.id,
        id,
        user.id,
        input.expected_revision,
        input.name.as_deref(),
        input.email.as_deref(),
        input.phone.as_deref(),
        input.note.as_deref().unwrap_or(""),
    )
    .await?;

    Ok(Redirect::to(format!("{ADM_LGPD_PATH}/{id}")).with("status", "Correção aplicada e registrada."))
}

pub async fn revoke_consent(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<RevisionInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let req = DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(ctx.firm.id) & DataSubjectRequest::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    user.authorize(DataSubjectRequestPolicy::manage, &req).await?;

    lgpd_requests::execute_consent_revocation(ctx.firm.id, id, user.id, input.expected_revision).await?;

    Ok(Redirect::to(format!("{ADM_LGPD_PATH}/{id}")).with("status", "Consentimentos revogados em todos os canais."))
}

pub async fn send_response(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<ResponseInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let req = DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(ctx.firm.id) & DataSubjectRequest::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    user.authorize(DataSubjectRequestPolicy::manage, &req).await?;

    lgpd_requests::send_response(ctx.firm.id, id, user.id, input.expected_revision, &input.response_text).await?;

    Ok(Redirect::to(format!("{ADM_LGPD_PATH}/{id}")).with("status", "Resposta registrada."))
}

mod interim;
mod view;

pub use interim::send_interim_response;

use laravel::auth::Authenticated;
use laravel::db::{self, FromRow};
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil::Date;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{DataSubjectRequest, DataSubjectRequestEvent, DataSubjectRequestPolicy, User};
use crate::services::lgpd_requests::deletion::DecisionTexts;
use crate::services::lgpd_requests::deletion::duties;
use crate::services::{lgpd_requests, retention};
use crate::support::lenient_encrypted::NotThePlaceholder;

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
    awaits_answer: bool,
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
    #[validate(required, max_length(500), NotThePlaceholder)]
    pub method: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateStatusInput {
    #[validate(required)]
    pub expected_revision: i64,
    #[validate(required)]
    pub status: String,
    #[validate(NotThePlaceholder)]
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
    #[validate(NotThePlaceholder)]
    pub reason: Option<String>,
    #[validate(NotThePlaceholder)]
    pub response_text: Option<String>,
    #[validate(NotThePlaceholder)]
    pub alone_reason: Option<String>,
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
    #[validate(required, NotThePlaceholder)]
    pub response_text: String,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DataSubjectRequestPolicy::view_any, ctx.firm.id).await?;

    let today = retention::today()?;
    let requests = load_request_rows(ctx.firm.id, today).await?;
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

/// Open requests first, by date. One that is decided but not answered is still open: the person has heard nothing.
async fn load_request_rows(firm_id: i64, today: Date) -> laravel::Result<Vec<RequestListRow>> {
    let requests = db::query!(
        "SELECT r.id, r.contact_id, c.name AS contact_name, r.request_type, r.channel,
                r.received_on, r.due_on, r.status, r.export_status,
                (r.due_on < {today} AND pending.is_pending) AS is_overdue, pending.awaits_answer,
                EXTRACT(EPOCH FROM r.simplified_replied_at)::bigint AS simplified_replied_at,
                r.revision
         FROM data_subject_requests r
         LEFT JOIN contacts c ON c.firm_id = r.firm_id AND c.id = r.contact_id
         CROSS JOIN LATERAL (
            SELECT r.request_type IN ('eliminacao', 'anonimizacao_bloqueio_eliminacao')
                AND r.status IN ('atendida', 'negada_parcial', 'negada')
                AND r.response_sent_at IS NULL AND r.pseudonymized_at IS NULL AS awaits_answer
         ) answer
         CROSS JOIN LATERAL (
            SELECT answer.awaits_answer,
                answer.awaits_answer OR r.status IN ('recebida', 'identidade_pendente', 'em_analise') AS is_pending
         ) pending
         WHERE r.firm_id = {firm_id}
         ORDER BY
            CASE WHEN pending.is_pending THEN 0 ELSE 1 END,
            r.due_on ASC,
            r.id DESC"
    )
    .select_as::<RequestListRow>()
    .await?;
    Ok(requests)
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
            summary: ev.summary_encrypted.shown("data_subject_request_events", ev.id),
            created_at: ev.created_at.as_second(),
        })
        .collect::<Vec<_>>();
    Ok(events)
}

async fn load_request(firm_id: i64, id: i64) -> laravel::Result<DataSubjectRequest> {
    DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(firm_id) & DataSubjectRequest::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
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

    let decider = duties::decider(ctx.firm.id, user.id, req.created_by_user_id).await?;
    let request_view = view::request_view(&req, deletion_preview.as_ref(), today, decider);
    let restricted_records = view::restricted_records(&req).await?;

    Ok(inertia::render(
        "Erp/Adm/LgpdRequestShow",
        props! {
            firm => ctx.firm,
            request => request_view,
            contact,
            events,
            deletion_preview,
            restricted_records,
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
        DecisionTexts {
            reason: input.reason.as_deref().unwrap_or(""),
            response_text: input.response_text.as_deref(),
            alone_reason: input.alone_reason.as_deref(),
        },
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

use std::sync::Arc;

use axum::extract::FromRequestParts;
use http::request::Parts;
use laravel::cookie::{Cookie, SameSite};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::ToSpan;
use serde::Serialize;
use serde_json::json;

use crate::http::handlers::law::secure_upload;
use crate::http::middleware::resolve_firm::resolve_public_firm;
use crate::models::{Deadline, DocumentRequirement, Firm, LegalCase, Publication, expected_kind_label_pt};
use crate::services::crm_funnel::field_error;
use crate::services::document_validation;
use crate::services::portal::{self, AuthenticatedPortalClient, PORTAL_SESSION_COOKIE, SESSION_MAX_HOURS};
use crate::services::vault::{self, MAX_DOCUMENT_BYTES, NewDocument};

pub struct PortalClient(pub Arc<AuthenticatedPortalClient>);

impl<S: Send + Sync> FromRequestParts<S> for PortalClient {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<Arc<AuthenticatedPortalClient>>()
            .cloned()
            .map(PortalClient)
            .ok_or_else(|| laravel::abort(401))
    }
}

pub struct ClientMeta {
    pub ip: Option<String>,
    pub user_agent: Option<String>,
}

impl<S: Send + Sync> FromRequestParts<S> for ClientMeta {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let user_agent = parts
            .headers
            .get(http::header::USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let ip = parts
            .extensions
            .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
            .map(|c| c.0.ip().to_string());
        Ok(Self { ip, user_agent })
    }
}

#[derive(Serialize)]
struct PortalFirmView {
    name: String,
    oab_registration: Option<String>,
    phone: Option<String>,
    whatsapp_number: Option<String>,
}

impl From<&Firm> for PortalFirmView {
    fn from(firm: &Firm) -> Self {
        Self {
            name: firm.name.clone(),
            oab_registration: firm.oab_registration.clone(),
            phone: firm.phone.clone(),
            whatsapp_number: firm.whatsapp_number.clone(),
        }
    }
}

#[derive(Serialize)]
struct PortalCaseSummary {
    id: i64,
    title: String,
    case_number: Option<String>,
    status: String,
    status_label: &'static str,
    court: Option<String>,
    portal_status_summary: Option<String>,
    open_requests_count: i64,
}

#[derive(Serialize)]
struct PortalMovementView {
    id: i64,
    availability_date: laravel::time::civil::Date,
    summary: String,
}

#[derive(Serialize)]
struct PortalDeadlineView {
    id: i64,
    title: String,
    kind: String,
    kind_label: &'static str,
    soft_deadline: laravel::time::civil::Date,
    fatal_deadline: laravel::time::civil::Date,
    status_label: &'static str,
}

#[derive(Serialize)]
struct PortalDocumentRequestView {
    id: i64,
    label: String,
    expected_kind_label: &'static str,
    instruction: Option<String>,
    due_on: Option<laravel::time::civil::Date>,
    status_label: &'static str,
    client_message: Option<String>,
    can_upload: bool,
}

#[laravel::input]
#[validate(anyone)]
pub struct RequestLoginInput {
    #[validate(required.message("Informe seu e-mail."), email.message("Informe um e-mail válido."), max_length(255))]
    pub email: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct VerifyOtpInput {
    #[validate(required.message("Informe seu e-mail."), email.message("Informe um e-mail válido."), max_length(255))]
    pub email: String,
    #[validate(required.message("Informe o código de acesso."), max_length(12))]
    pub code: String,
}

#[laravel::query]
pub struct MagicQuery {
    pub token: Option<String>,
}

fn portal_cookie_secure() -> bool {
    let cfg = laravel::config();
    cfg.session.secure.unwrap_or_else(|| {
        cfg.app.url.starts_with("https://") || cfg.app.env == laravel::config::app::Environment::Production
    })
}

fn portal_session_cookie(raw_token: String) -> Cookie {
    Cookie::new(PORTAL_SESSION_COOKIE, raw_token)
        .http_only(true)
        .same_site(SameSite::Lax)
        .path("/portal")
        .secure(portal_cookie_secure())
        .max_age(SESSION_MAX_HOURS.hours())
}

pub fn clear_portal_session_cookie() -> Cookie {
    Cookie::new(PORTAL_SESSION_COOKIE, "")
        .http_only(true)
        .same_site(SameSite::Lax)
        .path("/portal")
        .secure(portal_cookie_secure())
        .max_age(0.seconds())
}

fn case_status_label_pt(status: &str) -> &'static str {
    match status {
        "active" => "Em andamento",
        "suspended" => "Suspenso",
        "closed" => "Encerrado",
        "archived" => "Arquivado",
        _ => "Em andamento",
    }
}

fn deadline_kind_label_pt(kind: &str) -> &'static str {
    match kind {
        "procedural" => "Prazo processual",
        "substantive" => "Prazo material",
        _ => "Prazo",
    }
}

fn requirement_portal_status_pt(status: &str) -> &'static str {
    match status {
        "pendente" => "Pendente",
        "recebido" => "Recebido",
        "em_validacao" => "Em análise",
        "validado" => "Validado",
        "requer_atencao" | "recusado" => "Precisa de ajuste",
        _ => "Pendente",
    }
}

fn request_ip(request: &Request) -> Option<String> {
    Some(request.ip().to_string())
}

fn request_ua(request: &Request) -> Option<String> {
    request.header("user-agent").map(str::to_owned)
}

pub async fn show_login(request: Request) -> laravel::Result<Page> {
    let firm = resolve_public_firm(&request)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(inertia::render(
        "Portal/Login",
        props! {
            firm => PortalFirmView::from(&firm),
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn request_login(request: Request) -> laravel::Result<Redirect> {
    let origin = request.origin();
    let ip = request_ip(&request);
    let ua = request_ua(&request);
    let firm = resolve_public_firm(&request)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let input = request.parse::<RequestLoginInput>()?;
    portal::request_login(&firm, &input.email, &origin, ip.as_deref(), ua.as_deref()).await?;

    Ok(Redirect::to("/portal/codigo").with(
        "status",
        "Se o e-mail estiver habilitado para o portal neste escritório, enviaremos um link e um código de acesso.",
    ))
}

pub async fn show_code(request: Request) -> laravel::Result<Page> {
    let firm = resolve_public_firm(&request)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(inertia::render(
        "Portal/Code",
        props! {
            firm => PortalFirmView::from(&firm),
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn verify_code(request: Request) -> laravel::Result<Response> {
    let ip = request_ip(&request);
    let ua = request_ua(&request);
    let firm = resolve_public_firm(&request)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let input = request.parse::<VerifyOtpInput>()?;
    let Some((_contact, raw_session)) =
        portal::verify_otp_code(&firm, &input.email, &input.code, ip.as_deref(), ua.as_deref()).await?
    else {
        return Err(field_error("code", "Código inválido ou expirado."));
    };

    if let Ok(session) = request.session() {
        session.regenerate()?;
    }

    Ok(Redirect::to("/portal")
        .with_cookie(portal_session_cookie(raw_session))
        .into_response())
}

pub async fn verify_magic(Query(query): Query<MagicQuery>, request: Request) -> laravel::Result<Response> {
    let firm = resolve_public_firm(&request)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let token = query.token.unwrap_or_default();
    let ip = request_ip(&request);
    let ua = request_ua(&request);
    let Some((_contact, raw_session)) = portal::verify_magic_token(&firm, &token, ip.as_deref(), ua.as_deref()).await?
    else {
        return Ok(Redirect::to("/portal/entrar")
            .with(
                "status",
                "Link de acesso inválido ou expirado. Solicite um novo acesso.",
            )
            .into_response());
    };

    if let Ok(session) = request.session() {
        session.regenerate()?;
    }

    Ok(Redirect::to("/portal")
        .with_cookie(portal_session_cookie(raw_session))
        .into_response())
}

pub async fn privacy(request: Request) -> laravel::Result<Page> {
    let firm = resolve_public_firm(&request)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(inertia::render(
        "Portal/Privacy",
        props! {
            firm => PortalFirmView::from(&firm),
            privacy_version => portal::PRIVACY_NOTICE_VERSION,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn index(PortalClient(client): PortalClient) -> laravel::Result<Page> {
    let cases = LegalCase::query()
        .filter(
            LegalCase::firm_id.eq(client.firm.id)
                & LegalCase::contact_id.eq(Some(client.contact.id))
                & LegalCase::portal_enabled.eq(true)
                & LegalCase::is_sealed.eq(false),
        )
        .order_by(LegalCase::updated_at.desc())
        .order_by(LegalCase::id.desc())
        .get()
        .await?;

    let case_ids: Vec<i64> = cases.iter().map(|c| c.id).collect();
    let mut open_counts = std::collections::HashMap::<i64, i64>::new();
    if !case_ids.is_empty() {
        let reqs = DocumentRequirement::query()
            .filter(
                DocumentRequirement::firm_id.eq(client.firm.id)
                    & DocumentRequirement::contact_id.eq(client.contact.id)
                    & DocumentRequirement::legal_case_id.is_in(case_ids)
                    & DocumentRequirement::portal_requested.eq(true)
                    & DocumentRequirement::status.is_in(vec!["pendente", "requer_atencao", "recusado"]),
            )
            .get()
            .await?;
        for r in reqs {
            *open_counts.entry(r.legal_case_id).or_default() += 1;
        }
    }

    let case_views: Vec<PortalCaseSummary> = cases
        .into_iter()
        .map(|c| {
            let count = open_counts.get(&c.id).copied().unwrap_or(0);
            PortalCaseSummary {
                id: c.id,
                title: c.title,
                case_number: c.case_number,
                status_label: case_status_label_pt(&c.status),
                status: c.status,
                court: c.court,
                portal_status_summary: c
                    .portal_status_summary_encrypted
                    .as_ref()
                    .map(|s| s.as_str().to_string()),
                open_requests_count: count,
            }
        })
        .collect();

    Ok(inertia::render(
        "Portal/Index",
        props! {
            firm => PortalFirmView::from(&client.firm),
            contact_name => client.contact.name.clone(),
            cases => case_views,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn show_case(
    PortalClient(client): PortalClient,
    Params(case_id): Params<i64>,
    request: Request,
) -> laravel::Result<Page> {
    let legal_case = LegalCase::query()
        .filter(
            LegalCase::firm_id.eq(client.firm.id)
                & LegalCase::id.eq(case_id)
                & LegalCase::contact_id.eq(Some(client.contact.id))
                & LegalCase::portal_enabled.eq(true)
                & LegalCase::is_sealed.eq(false),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    let movements = Publication::query()
        .filter(
            Publication::firm_id.eq(client.firm.id)
                & Publication::legal_case_id.eq(Some(legal_case.id))
                & Publication::portal_visible.eq(true)
                & Publication::portal_summary_approved_at.is_not_null()
                & Publication::portal_summary_encrypted.is_not_null(),
        )
        .order_by(Publication::availability_date.desc())
        .order_by(Publication::id.desc())
        .limit(50)
        .get()
        .await?
        .into_iter()
        .filter_map(|p| {
            let summary = p.portal_summary_encrypted.as_ref()?.as_str().to_string();
            Some(PortalMovementView {
                id: p.id,
                availability_date: p.availability_date,
                summary,
            })
        })
        .collect::<Vec<_>>();

    let deadlines = Deadline::query()
        .filter(
            Deadline::firm_id.eq(client.firm.id)
                & Deadline::legal_case_id.eq(legal_case.id)
                & Deadline::portal_visible.eq(true)
                & Deadline::cancelled_at.is_null(),
        )
        .order_by(Deadline::fatal_deadline.asc())
        .order_by(Deadline::id.asc())
        .limit(50)
        .get()
        .await?
        .into_iter()
        .map(|d| {
            let status_label = if d.completed_at.is_some() {
                "Concluído"
            } else {
                "Em aberto"
            };
            PortalDeadlineView {
                id: d.id,
                title: d.title,
                kind_label: deadline_kind_label_pt(&d.kind),
                kind: d.kind,
                soft_deadline: d.soft_deadline,
                fatal_deadline: d.fatal_deadline,
                status_label,
            }
        })
        .collect::<Vec<_>>();

    let requests = DocumentRequirement::query()
        .filter(
            DocumentRequirement::firm_id.eq(client.firm.id)
                & DocumentRequirement::legal_case_id.eq(legal_case.id)
                & DocumentRequirement::contact_id.eq(client.contact.id)
                & DocumentRequirement::portal_requested.eq(true),
        )
        .order_by(DocumentRequirement::id.desc())
        .get()
        .await?
        .into_iter()
        .map(|r| {
            let can_upload = matches!(r.status.as_str(), "pendente" | "requer_atencao" | "recusado");
            let client_message = if matches!(r.status.as_str(), "requer_atencao" | "recusado") {
                r.portal_client_message_encrypted
                    .as_ref()
                    .map(|m| m.as_str().to_string())
            } else {
                None
            };
            PortalDocumentRequestView {
                id: r.id,
                label: r.label_encrypted.as_str().to_string(),
                expected_kind_label: expected_kind_label_pt(&r.expected_kind),
                instruction: r.portal_instruction_encrypted.as_ref().map(|i| i.as_str().to_string()),
                due_on: r.portal_due_on,
                status_label: requirement_portal_status_pt(&r.status),
                client_message,
                can_upload,
            }
        })
        .collect::<Vec<_>>();

    let ip = request_ip(&request);
    let ua = request_ua(&request);
    portal::record_audit(
        client.firm.id,
        Some(client.contact.id),
        Some(legal_case.id),
        None,
        "portal.case.viewed",
        ip.as_deref(),
        ua.as_deref(),
        json!({}),
    )
    .await?;

    let case_view = PortalCaseSummary {
        id: legal_case.id,
        title: legal_case.title,
        case_number: legal_case.case_number,
        status_label: case_status_label_pt(&legal_case.status),
        status: legal_case.status,
        court: legal_case.court,
        portal_status_summary: legal_case
            .portal_status_summary_encrypted
            .as_ref()
            .map(|s| s.as_str().to_string()),
        open_requests_count: requests.iter().filter(|r| r.can_upload).count() as i64,
    };

    Ok(inertia::render(
        "Portal/CaseShow",
        props! {
            firm => PortalFirmView::from(&client.firm),
            contact_name => client.contact.name.clone(),
            legal_case => case_view,
            movements => movements,
            deadlines => deadlines,
            document_requests => requests,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn upload_document(
    PortalClient(client): PortalClient,
    meta: ClientMeta,
    Params(req_id): Params<i64>,
    request: secure_upload::SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    Box::pin(async move {
        let mut req = DocumentRequirement::query()
            .filter(
                DocumentRequirement::firm_id.eq(client.firm.id)
                    & DocumentRequirement::id.eq(req_id)
                    & DocumentRequirement::contact_id.eq(client.contact.id)
                    & DocumentRequirement::portal_requested.eq(true),
            )
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))?;

        let legal_case = LegalCase::query()
            .filter(
                LegalCase::firm_id.eq(client.firm.id)
                    & LegalCase::id.eq(req.legal_case_id)
                    & LegalCase::contact_id.eq(Some(client.contact.id))
                    & LegalCase::portal_enabled.eq(true)
                    & LegalCase::is_sealed.eq(false),
            )
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))?;

        if !matches!(req.status.as_str(), "pendente" | "requer_atencao" | "recusado") {
            return Err(field_error("file", "Esta solicitação já foi recebida ou validada."));
        }

        let input = secure_upload::parse(request, "file", MAX_DOCUMENT_BYTES).await?;
        let title = format!("Portal — {}", req.label_encrypted.as_str());
        let doc = Box::pin(vault::store_bytes(
            client.firm.id,
            NewDocument {
                title: &title,
                kind: "other",
                legal_case_id: Some(legal_case.id),
                contact_id: Some(client.contact.id),
                uploaded_by_id: None,
                retention_obligation: false,
                source_filing_proof_id: None,
                record_upload: false,
            },
            input.bytes,
        ))
        .await?;

        Box::pin(document_validation::validate_from_portal(&mut req, &doc)).await?;

        record_portal_upload_capture(
            client.firm.id,
            &client.contact,
            &meta,
            req.id,
            doc.id,
            req.label_encrypted.as_str(),
        )
        .await?;

        Box::pin(portal::record_audit(
            client.firm.id,
            Some(client.contact.id),
            Some(legal_case.id),
            None,
            "portal.document.uploaded",
            meta.ip.as_deref(),
            meta.user_agent.as_deref(),
            json!({ "requirement_id": req.id, "vault_document_id": doc.id }),
        ))
        .await?;

        Ok(Redirect::to(format!("/portal/processos/{}", legal_case.id))
            .with("status", "Documento enviado com sucesso."))
    })
    .await
}

async fn record_portal_upload_capture(
    firm_id: i64,
    contact: &crate::models::Contact,
    meta: &ClientMeta,
    req_id: i64,
    doc_id: i64,
    label: &str,
) -> laravel::Result<()> {
    Box::pin(async move {
        crate::services::channel_capture::capture(
            firm_id,
            crate::services::channel_capture::CaptureChannel::ClientPortal,
            crate::services::channel_capture::CaptureSender {
                contact_id: Some(contact.id),
                name: Some(contact.name.clone()),
                email: contact.email.clone(),
                email_verified: contact.email.is_some(),
                ip_address: meta.ip.clone(),
                user_agent: meta.user_agent.clone(),
                ..Default::default()
            },
            crate::services::channel_capture::CapturePayload {
                entry_point: Some(format!("portal_request:{req_id}")),
                external_id: Some(format!("portal_upload:{req_id}:{doc_id}")),
                subject: Some(format!("Documento enviado no portal: {label}")),
                interaction_kind: Some("documentos".to_owned()),
                portal_requirement_id: Some(req_id),
                needs_human_reply: true,
                ..Default::default()
            },
        )
        .await?;
        Ok(())
    })
    .await
}

pub async fn logout(PortalClient(client): PortalClient, request: Request) -> laravel::Result<Response> {
    let ip = request_ip(&request);
    let ua = request_ua(&request);
    portal::logout_session(&client, ip.as_deref(), ua.as_deref()).await?;
    inertia::clear_history()?;

    Ok(Redirect::to("/portal/entrar")
        .with_cookie(clear_portal_session_cookie())
        .with("status", "Sessão encerrada.")
        .into_response())
}

pub async fn logout_everywhere(PortalClient(client): PortalClient, request: Request) -> laravel::Result<Response> {
    let ip = request_ip(&request);
    let ua = request_ua(&request);
    portal::logout_everywhere(&client, ip.as_deref(), ua.as_deref()).await?;
    inertia::clear_history()?;

    Ok(Redirect::to("/portal/entrar")
        .with_cookie(clear_portal_session_cookie())
        .with("status", "Todas as sessões do portal foram encerradas.")
        .into_response())
}

#[laravel::input]
#[validate(anyone)]
pub struct PortalDataSubjectRequestInput {
    #[validate(required)]
    pub request_type: String,
}

#[derive(Serialize)]
struct PortalLgpdRequestView {
    id: i64,
    request_type: String,
    received_on: laravel::time::civil::Date,
    due_on: laravel::time::civil::Date,
    status: String,
    response_text: Option<String>,
    response_sent_at: Option<i64>,
    export_status: Option<String>,
    export_expires_at: Option<i64>,
    can_download_export: bool,
}

pub async fn my_data(PortalClient(client): PortalClient) -> laravel::Result<Page> {
    let now = laravel::now().timestamp();
    let rows = crate::models::DataSubjectRequest::query()
        .filter(
            crate::models::DataSubjectRequest::firm_id.eq(client.firm.id)
                & crate::models::DataSubjectRequest::contact_id.eq(Some(client.contact.id)),
        )
        .order_by(crate::models::DataSubjectRequest::id.desc())
        .get()
        .await?;

    let requests = rows
        .into_iter()
        .map(|r| {
            let can_download = r.channel == "client_portal"
                && r.export_status.as_deref() == Some("ready")
                && r.export_expires_at.is_some_and(|exp| exp > now);
            let response_text = if r.response_sent_at.is_some() && r.response_channel.as_deref() == Some("portal") {
                r.response_text_encrypted.as_ref().map(|t| t.as_str().to_string())
            } else {
                None
            };
            PortalLgpdRequestView {
                id: r.id,
                request_type: r.request_type,
                received_on: r.received_on,
                due_on: r.due_on,
                status: r.status,
                response_text,
                response_sent_at: r.response_sent_at.map(|t| t.as_second()),
                export_status: r.export_status,
                export_expires_at: r.export_expires_at.map(|t| t.as_second()),
                can_download_export: can_download,
            }
        })
        .collect::<Vec<_>>();

    Ok(inertia::render(
        "Portal/MyData",
        props! {
            firm => PortalFirmView::from(&client.firm),
            contact_name => client.contact.name.clone(),
            contact_email => client.contact.email.clone(),
            requests,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn store_my_data_request(
    PortalClient(client): PortalClient,
    Valid(input): Valid<PortalDataSubjectRequestInput>,
) -> laravel::Result<Redirect> {
    crate::services::lgpd_requests::create_portal_request(client.firm.id, client.contact.id, &input.request_type)
        .await?;

    Ok(Redirect::to("/portal/meus-dados").with(
        "status",
        "Solicitação registrada. Prazo legal de resposta: até 15 dias.",
    ))
}

pub async fn download_my_data_export(
    PortalClient(client): PortalClient,
    Params(id): Params<i64>,
) -> laravel::Result<Response> {
    let req = crate::models::DataSubjectRequest::query()
        .filter(
            crate::models::DataSubjectRequest::firm_id.eq(client.firm.id)
                & crate::models::DataSubjectRequest::id.eq(id)
                & crate::models::DataSubjectRequest::contact_id.eq(Some(client.contact.id))
                & crate::models::DataSubjectRequest::channel.eq("client_portal"),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    let bytes = crate::services::lgpd_requests::download_export(client.firm.id, req.id, "portal_client", None).await?;
    let filename = format!("meus-dados-lgpd-{}.zip", req.id);
    Ok(laravel::http::Download::new(&filename, bytes)
        .content_type("application/zip")
        .with_headers([
            ("content-disposition", format!("attachment; filename=\"{filename}\"")),
            ("x-content-type-options", "nosniff".to_owned()),
            ("cache-control", "private, no-store".to_owned()),
        ])
        .into_response())
}

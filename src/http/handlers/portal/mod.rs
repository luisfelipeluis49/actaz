mod account;
mod cases;
mod login;
mod uploads;

pub use account::{
    PortalDataSubjectRequestInput, download_my_data_export, logout, logout_everywhere, my_data, store_my_data_request,
};
pub use cases::{index, show_case};
pub use login::{privacy, request_login, show_code, show_login, verify_code, verify_magic};
pub use uploads::upload_document;

use crate::models::Firm;
use crate::services::portal::{AuthenticatedPortalClient, PORTAL_SESSION_COOKIE, SESSION_MAX_HOURS};
use axum::extract::FromRequestParts;
use http::request::Parts;
use laravel::cookie::{Cookie, SameSite};
use laravel::prelude::*;
use laravel::time::ToSpan;
use serde::Serialize;
use std::sync::Arc;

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

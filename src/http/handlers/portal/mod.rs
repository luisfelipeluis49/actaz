mod account;
mod cases;
mod invoices;
mod login;
mod own_files;
mod released_files;
mod uploads;

pub use account::{
    PortalDataSubjectRequestInput, download_my_data_export, logout, logout_everywhere, my_data, store_my_data_request,
};
pub use cases::{index, show_case};
pub use invoices::{download_invoice, list_invoices, show_invoice};
pub use login::{privacy, request_login, show_code, show_login, show_magic_confirm, verify_code, verify_magic};
pub use own_files::download_own_file;
pub use released_files::download_released_file;
pub use uploads::upload_document;

use crate::config::deployment::counts_as_production;
use crate::models::Firm;
use crate::services::portal::{AuthenticatedPortalClient, PORTAL_SESSION_COOKIE, SESSION_MAX_HOURS};
use crate::services::public_site::PublicSite;
use axum::extract::FromRequestParts;
use http::request::Parts;
use laravel::cookie::{Cookie, SameSite};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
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

/// Who sent a request of the portal. `require_portal_session` notes it, because only the whole request knows the
/// client's address behind a proxy (#486).
#[derive(Clone)]
pub struct ClientMeta {
    pub ip: Option<String>,
    pub user_agent: Option<String>,
}

impl ClientMeta {
    pub fn of(request: &Request) -> Self {
        Self {
            ip: request_ip(request),
            user_agent: request_ua(request),
        }
    }

    /// The address and the browser, as the log of the portal takes them.
    fn as_pair(&self) -> (Option<&str>, Option<&str>) {
        (self.ip.as_deref(), self.user_agent.as_deref())
    }
}

impl<S: Send + Sync> FromRequestParts<S> for ClientMeta {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<Self>()
            .cloned()
            .ok_or_else(|| laravel::abort(401))
    }
}

#[derive(Serialize)]
struct PortalFirmView {
    name: String,
    slug: String,
    oab_registration: Option<String>,
    /// The phone on the firm's website: these pages open without an account.
    phone: Option<String>,
    whatsapp_number: Option<String>,
}

impl From<&Firm> for PortalFirmView {
    fn from(firm: &Firm) -> Self {
        Self {
            name: firm.name.clone(),
            slug: firm.slug.clone(),
            oab_registration: firm.oab_registration.clone(),
            phone: PublicSite::of(firm).phone.map(|phone| phone.text),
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
struct PortalCaseActExplanationView {
    id: i64,
    source_kind: String,
    act_kind: String,
    act_kind_label: &'static str,
    act_date: Option<laravel::time::civil::Date>,
    explanation: String,
    approved_at: Option<String>,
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
    /// What the client already sent for this request, newest first.
    own_files: Vec<own_files::PortalOwnFileView>,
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

#[laravel::input]
#[validate(anyone)]
pub struct ConfirmMagicInput {
    #[validate(required.message("Link de acesso inválido."), max_length(256))]
    pub token: String,
}

#[laravel::query]
pub struct MagicQuery {
    pub token: Option<String>,
}

pub(super) const FIRM_AUTH_LIMIT_PER_MINUTE: u32 = 60;
pub(super) const FIRM_UPLOAD_LIMIT_PER_MINUTE: u32 = 120;
pub(super) const FIRM_IP_LOGIN_LIMIT_PER_HOUR: u32 = 15;
pub(super) const CLIENT_DOWNLOAD_LIMIT_PER_MINUTE: u32 = 30;

pub(super) async fn enforce_firm_auth_limit(firm_id: i64) -> laravel::Result<()> {
    rate_limit::attempt(
        &format!("portal-firm:{firm_id}"),
        Limit::per_minute(FIRM_AUTH_LIMIT_PER_MINUTE),
    )
    .await??;
    Ok(())
}

pub(super) async fn enforce_firm_ip_login_limit(firm_id: i64, ip: &str) -> laravel::Result<()> {
    rate_limit::attempt(
        &format!("portal-login-ip:{firm_id}:{ip}"),
        Limit::per_hour(FIRM_IP_LOGIN_LIMIT_PER_HOUR),
    )
    .await??;
    Ok(())
}

pub(super) async fn enforce_firm_upload_limit(firm_id: i64) -> laravel::Result<()> {
    rate_limit::attempt(
        &format!("portal-firm-upload:{firm_id}"),
        Limit::per_minute(FIRM_UPLOAD_LIMIT_PER_MINUTE),
    )
    .await??;
    Ok(())
}

/// Reading a file and drawing a PDF cost more than a page.
pub(super) async fn enforce_client_download_limit(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    rate_limit::attempt(
        &format!("portal-download:{firm_id}:{contact_id}"),
        Limit::per_minute(CLIENT_DOWNLOAD_LIMIT_PER_MINUTE),
    )
    .await??;
    Ok(())
}

fn portal_cookie_secure() -> bool {
    let cfg = laravel::config();
    cfg.session
        .secure
        .unwrap_or_else(|| cfg.app.url.starts_with("https://") || counts_as_production(&cfg.app.env))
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
        "criminal" => "Prazo processual penal",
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

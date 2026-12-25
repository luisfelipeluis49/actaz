use crate::http::links::firm_address;
use crate::http::middleware::resolve_firm::resolve_public_firm;
use crate::services::crm_funnel::field_error;
use crate::services::portal::{self};
use crate::support::br_phone::display_phone;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use super::{
    ConfirmMagicInput, MagicQuery, PortalFirmView, RequestLoginInput, VerifyOtpInput, enforce_firm_auth_limit,
    enforce_firm_ip_login_limit, portal_session_cookie, request_ip, request_ua,
};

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
    let ip = request_ip(&request);
    let ua = request_ua(&request);
    let firm = resolve_public_firm(&request)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let origin = firm_address(&request, &firm);
    enforce_firm_auth_limit(firm.id).await?;
    if let Some(ip_str) = ip.as_deref() {
        enforce_firm_ip_login_limit(firm.id, ip_str).await?;
    }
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
    enforce_firm_auth_limit(firm.id).await?;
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

/// Renders the confirmation page for a magic link without consuming the token (scanner-safe GET).
pub async fn show_magic_confirm(Query(query): Query<MagicQuery>, request: Request) -> laravel::Result<Page> {
    let firm = resolve_public_firm(&request)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let raw = query.token.unwrap_or_default().trim().to_owned();
    let token = if raw.len() <= 256 { raw } else { String::new() };
    let has_token = !token.is_empty();
    Ok(inertia::render(
        "Portal/MagicConfirm",
        props! {
            firm => PortalFirmView::from(&firm),
            token => token,
            has_token => has_token,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store")
    .with_header("referrer-policy", "no-referrer"))
}

pub async fn verify_magic(request: Request) -> laravel::Result<Response> {
    let firm = resolve_public_firm(&request)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    enforce_firm_auth_limit(firm.id).await?;
    let ip = request_ip(&request);
    let ua = request_ua(&request);
    let input = request.parse::<ConfirmMagicInput>()?;
    let Some((_contact, raw_session)) =
        portal::verify_magic_token(&firm, &input.token, ip.as_deref(), ua.as_deref()).await?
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
    let contact = firm.revocation_contact().unwrap_or_default();
    Ok(inertia::render(
        "Portal/Privacy",
        props! {
            firm => PortalFirmView::from(&firm),
            privacy_contact => json!({ "email": contact.email, "phone": contact.phone.as_deref().map(display_phone) }),
            privacy_version => portal::PRIVACY_NOTICE_VERSION,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

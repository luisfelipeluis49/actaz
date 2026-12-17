use crate::http::middleware::resolve_firm::resolve_public_firm;
use crate::services::crm_funnel::field_error;
use crate::services::portal::{self};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use super::{
    MagicQuery, PortalFirmView, RequestLoginInput, VerifyOtpInput, portal_session_cookie, request_ip, request_ua,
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

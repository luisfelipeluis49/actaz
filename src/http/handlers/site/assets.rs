use laravel::prelude::*;
use laravel::storage;

use crate::config::filesystems::PUBLIC_SITE_ASSETS_DISK;
use crate::http::middleware::resolve_firm::require_public_firm;
use crate::models::FirmSiteTheme;
use crate::services::public_site;
use crate::services::site_theme::{self, AssetKind};

pub async fn logo(request: Request) -> laravel::Result<Response> {
    serve_public_asset(&request, AssetKind::Logo).await
}

pub async fn favicon(request: Request) -> laravel::Result<Response> {
    serve_public_asset(&request, AssetKind::Favicon).await
}

/// The tab icon of a firm that has uploaded none: its initials in its colours.
pub async fn initials_icon(request: Request) -> laravel::Result<Response> {
    let firm = require_public_firm(&request).await?;
    let theme = site_theme::resolve_for_firm(Some(&firm)).await?;
    Ok(public_site::icon_svg(&public_site::initials(&firm.name), &theme.colors)
        .with_header("content-type", "image/svg+xml")
        .with_header("x-content-type-options", "nosniff")
        .with_header("vary", "Host")
        .with_header("cache-control", "public, max-age=3600"))
}

async fn serve_public_asset(request: &Request, kind: AssetKind) -> laravel::Result<Response> {
    let firm = require_public_firm(request).await?;
    let theme = FirmSiteTheme::query()
        .filter(FirmSiteTheme::firm_id.eq(firm.id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let (path, mime) = match kind {
        AssetKind::Logo => (theme.logo_path, theme.logo_mime_type),
        AssetKind::Favicon => (theme.favicon_path, theme.favicon_mime_type),
    };
    let path = path.ok_or_else(|| laravel::abort(404))?;
    let mime = mime.unwrap_or_else(|| "image/png".to_owned());
    let bytes = storage::disk(PUBLIC_SITE_ASSETS_DISK)?
        .get(&path)
        .await
        .map_err(|_| laravel::abort(404))?;

    let requested_version = request.uri().query().and_then(|q| {
        q.split('&')
            .find_map(|pair| pair.strip_prefix("v="))
            .and_then(|v| v.parse::<i64>().ok())
    });
    let cache_control = if requested_version == Some(theme.revision) {
        "public, max-age=31536000, immutable"
    } else {
        "public, max-age=3600"
    };

    Ok(bytes
        .with_header("content-type", &mime)
        .with_header("x-content-type-options", "nosniff")
        .with_header("vary", "Host")
        .with_header("cache-control", cache_control))
}

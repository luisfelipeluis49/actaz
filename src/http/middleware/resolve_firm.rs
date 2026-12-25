use std::sync::Arc;

use laravel::http::IntoResponse;
use laravel::http::{Next, Request, Response, middleware};
use laravel::prelude::Redirect;

use crate::config::site::Site;
use crate::models::Firm;
pub use crate::models::firm_context::FirmContext;
use crate::support::i18n::SITE_INTAKE_UNAVAILABLE_PT_BR;

pub fn is_marketing_request(request: &Request) -> bool {
    let config = laravel::config();
    config.section::<Site>().is_marketing_host(&request.host())
}

/// `www.<marketing host>` permanently redirects to the canonical origin, keeping path and query,
/// so it never falls through to a tenant or the default site.
#[middleware]
pub async fn redirect_marketing_www(request: Request, next: Next) -> Response {
    let target = {
        let config = laravel::config();
        let site = config.section::<Site>();
        site.is_marketing_www_host(&request.host())
            .then(|| site.marketing_origin())
            .flatten()
    };
    let Some(origin) = target else {
        return next.run(request).await;
    };
    let path_and_query = request.uri().path_and_query().map_or("/", |value| value.as_str());
    Redirect::to(format!("{origin}{path_and_query}"))
        .permanent()
        .into_response()
}

#[middleware]
pub async fn require_marketing_host(request: Request, next: Next) -> laravel::Result<Response> {
    if !is_marketing_request(&request) {
        return Err(laravel::abort(404));
    }
    Ok(next.run(request).await)
}

/// The firm of the host. `None` for the marketing host and for a host of no firm.
pub async fn resolve_public_firm(request: &Request) -> laravel::Result<Option<Firm>> {
    // Marketing host never resolves to a tenant firm or the development fallback slug.
    let host = request.host();
    let config = laravel::config();
    let site = config.section::<Site>();
    if site.is_marketing_host(&host) {
        return Ok(None);
    }

    // The framework resolves the trusted host and strips its port.
    let domain = host.strip_suffix('.').unwrap_or(&host).to_ascii_lowercase();
    if let Some(firm) = Firm::query().filter(Firm::domain.eq(domain)).first().await? {
        return Ok(Some(firm));
    }

    let Some(slug) = site.development_fallback_slug() else {
        return Ok(None);
    };
    Firm::query().filter(Firm::slug.eq(slug)).first().await
}

/// The firm of the host, or a 404.
pub async fn require_public_firm(request: &Request) -> laravel::Result<Firm> {
    resolve_public_firm(request).await?.ok_or_else(|| laravel::abort(404))
}

/// Guards every content page and form of a firm's website: with the website off they do not exist (ADR 0091). The
/// marketing site shares some of the paths and has no such switch.
#[middleware]
pub async fn require_public_website(request: Request, next: Next) -> laravel::Result<Response> {
    if !is_marketing_request(&request) && !require_public_firm(&request).await?.website_enabled {
        return Err(laravel::abort(404));
    }
    Ok(next.run(request).await)
}

#[middleware]
pub async fn require_public_intake(mut request: Request, next: Next) -> laravel::Result<Response> {
    let firm = require_public_firm(&request).await?;
    if firm.published_site_identity().is_none() {
        return Err(laravel::abort_with(403, SITE_INTAKE_UNAVAILABLE_PT_BR));
    }
    request.extensions_mut().insert(Arc::new(firm));
    Ok(next.run(request).await)
}

pub fn intake_firm(request: &Request) -> laravel::Result<&Firm> {
    request
        .extension::<Arc<Firm>>()
        .map(Arc::as_ref)
        .ok_or_else(|| laravel::abort(404))
}

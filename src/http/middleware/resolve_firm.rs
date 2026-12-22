use std::sync::Arc;

use laravel::http::IntoResponse;
use laravel::http::{Next, Request, Response, middleware};
use laravel::prelude::Redirect;

use crate::config::site::Site;
use crate::models::{Firm, FirmUser, User};
use crate::support::i18n::SITE_INTAKE_UNAVAILABLE_PT_BR;

pub struct FirmContext {
    pub firm: Firm,
    pub membership: FirmUser,
}

impl FirmContext {
    pub async fn resolve_for_user(user: &User) -> laravel::Result<Self> {
        let Some(membership) = Box::pin(FirmUser::active_for_user(user.id)).await? else {
            return Err(laravel::abort(403));
        };

        let firm = Box::pin(Firm::find_or_fail(membership.firm_id)).await?;

        Ok(Self { firm, membership })
    }

    /// The user's active membership in this firm, for work that already knows its firm (a job, the assistant): the
    /// user's first active firm may be another one by then.
    pub async fn resolve_in_firm(user: &User, firm_id: i64) -> laravel::Result<Self> {
        let Some(membership) = Box::pin(FirmUser::active_in_firm(user.id, firm_id)).await? else {
            return Err(laravel::abort(403));
        };
        let firm = Box::pin(Firm::find_or_fail(firm_id)).await?;

        Ok(Self { firm, membership })
    }
}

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

pub async fn resolve_public_firm(request: &Request) -> laravel::Result<Option<Firm>> {
    // Marketing host never resolves to a tenant firm or the development fallback slug.
    let host = request.host();
    let config = laravel::config();
    let site = config.section::<Site>();
    if site.is_marketing_host(&host) {
        return Err(laravel::abort(404));
    }

    // The framework resolves the trusted host and strips its port.
    let domain = host.strip_suffix('.').unwrap_or(&host).to_ascii_lowercase();
    if let Some(firm) = Firm::query().filter(Firm::domain.eq(domain)).first().await? {
        return Ok(Some(firm));
    }

    let Some(slug) = site.development_fallback_slug() else {
        return Err(laravel::abort(404));
    };
    Firm::query().filter(Firm::slug.eq(slug)).first().await
}

#[middleware]
pub async fn require_public_intake(mut request: Request, next: Next) -> laravel::Result<Response> {
    let firm = resolve_public_firm(&request)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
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

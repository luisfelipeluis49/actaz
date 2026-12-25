use laravel::config::app::Environment;
use laravel::container::resolve;
use laravel::http::{Next, Request, Response, middleware};

use crate::config::site::{Site, normalize_host};
use crate::services::firm_hosts::FirmHosts;

/// Answers only for the hosts that ActaZ serves (#486, ADR 0090). Redirects and cookies follow the host of the request,
/// so a made-up host must not get an answer.
///
/// It replaces `TrustHosts` of laravel-rust, which knows only `APP_URL` and refused every firm with its own domain.
/// Like that one, it checks nothing in the `local` and `testing` environments.
#[middleware]
pub async fn refuse_unknown_hosts(request: Request, next: Next) -> laravel::Result<Response> {
    let environment = laravel::config().app.env.clone();
    let checked = !matches!(environment, Environment::Local | Environment::Testing);
    if names_another_host(&request) || (checked && !is_served_host(&request.host()).await?) {
        return Err(laravel::abort_with(400, "Bad request."));
    }
    Ok(next.run(request).await)
}

/// The host of `APP_URL` and its subdomains, the marketing site, and the domain of every firm.
pub async fn is_served_host(host: &str) -> laravel::Result<bool> {
    let Some(host) = normalize_host(host) else {
        return Ok(false);
    };
    let config = laravel::config();
    let site = config.section::<Site>();
    if is_host_of(&config.app.url, &host) || site.is_marketing_host(&host) || site.is_marketing_www_host(&host) {
        return Ok(true);
    }
    Ok(resolve::<FirmHosts>().await?.serves(&host).await)
}

fn is_host_of(app_url: &str, host: &str) -> bool {
    let authority = app_url.split_once("://").map_or(app_url, |(_, rest)| rest);
    let authority = authority.split('/').next().unwrap_or_default();
    normalize_host(authority)
        .is_some_and(|app_host| host == app_host || host.strip_suffix(&app_host).is_some_and(|sub| sub.ends_with('.')))
}

/// True when a trusted proxy hands on an `X-Forwarded-Host` that is not the `Host` of the request. laravel-rust prefers
/// that header, so a visitor whose proxy does not remove it could choose the firm. From any other sender the framework
/// has already removed it.
fn names_another_host(request: &Request) -> bool {
    let authority = request.uri().authority().map(|authority| authority.as_str());
    let host = request.header("host").or(authority).unwrap_or_default();
    request
        .headers()
        .get_all("x-forwarded-host")
        .iter()
        .any(|value| !value.to_str().is_ok_and(|value| value.eq_ignore_ascii_case(host)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_url_covers_its_host_and_subdomains_only() {
        for host in ["actaz.test", "erp.actaz.test", "a.b.actaz.test"] {
            assert!(is_host_of("https://actaz.test:8443/base", host), "{host}");
        }
        for host in ["evilactaz.test", "actaz.test.evil.test", ".test", "test"] {
            assert!(!is_host_of("https://actaz.test", host), "{host}");
        }
    }
}

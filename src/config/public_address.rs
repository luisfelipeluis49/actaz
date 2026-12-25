//! The addresses that ActaZ writes into e-mails and shows to other services (#486, ADR 0090).

use laravel::config::app::App;

use super::deployment::counts_as_production;

/// The address at which people reach `host`, with the scheme and port of `APP_URL`. In production it is always `https`,
/// and an `APP_URL` without `https` does not decide the port either.
pub fn public_origin(app: &App, host: &str) -> String {
    let url = UrlParts::of(&app.url);
    if counts_as_production(&app.env) && url.scheme != "https" {
        return format!("https://{host}");
    }
    format!("{}://{host}{}", url.scheme, url.port)
}

/// The address for links to the pages of a firm. It does not come from the request, whose scheme, host and port depend
/// on the proxy and on the sender. A firm without a domain is reached at `APP_URL`.
pub fn firm_origin(app: &App, domain: Option<&str>) -> String {
    public_origin(app, domain.unwrap_or(UrlParts::of(&app.url).host))
}

struct UrlParts<'a> {
    scheme: &'a str,
    host: &'a str,
    /// With its colon, or empty.
    port: &'a str,
}

impl<'a> UrlParts<'a> {
    fn of(url: &'a str) -> Self {
        let (scheme, rest) = url.split_once("://").unwrap_or(("http", url));
        let authority = rest.split('/').next().unwrap_or_default();
        let is_port = |start: &usize| authority[start + 1..].bytes().all(|byte| byte.is_ascii_digit());
        let end = authority.rfind(':').filter(is_port).unwrap_or(authority.len());
        let (host, port) = authority.split_at(end);
        Self { scheme, host, port }
    }
}

#[cfg(test)]
mod tests {
    use laravel::config::app::Environment;

    use super::*;

    fn app(env: &str, url: &str) -> App {
        App {
            env: env.parse::<Environment>().expect("never fails"),
            url: url.to_owned(),
            ..App::default()
        }
    }

    #[test]
    fn production_links_use_https_whatever_app_url_says() {
        for env in ["production", "prod"] {
            for (url, expected) in [
                ("https://erp.actaz.test", "https://escritorio.com.br"),
                ("https://erp.actaz.test:8443/", "https://escritorio.com.br:8443"),
                ("http://localhost:8000", "https://escritorio.com.br"),
            ] {
                assert_eq!(firm_origin(&app(env, url), Some("escritorio.com.br")), expected);
            }
        }
    }

    #[test]
    fn other_environments_keep_the_scheme_and_port_of_app_url() {
        for (env, url, expected) in [
            ("local", "http://127.0.0.1:8000", "http://escritorio.com.br:8000"),
            ("staging", "https://staging.test/", "https://escritorio.com.br"),
        ] {
            assert_eq!(firm_origin(&app(env, url), Some("escritorio.com.br")), expected);
        }
    }

    #[test]
    fn a_firm_without_a_domain_is_reached_at_app_url() {
        for (env, url, expected) in [
            ("production", "http://erp.actaz.test:8000", "https://erp.actaz.test"),
            ("production", "https://erp.actaz.test/base", "https://erp.actaz.test"),
            ("testing", "http://[::1]:8000", "http://[::1]:8000"),
            ("testing", "http://[::1]", "http://[::1]"),
        ] {
            assert_eq!(firm_origin(&app(env, url), None), expected);
        }
    }
}

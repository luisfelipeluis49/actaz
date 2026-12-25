use laravel::config::Section;
use laravel::config::app::Environment;

#[derive(Section)]
pub struct Site {
    #[env("APP_ENV", default = Environment::Production)]
    environment: Environment,
    /// The firm of a host that no firm has, only in the local and testing environments.
    #[env("ACTAZ_DEFAULT_FIRM_SLUG", default = "gammaro-goncalves")]
    default_firm_slug: String,
    #[env("ACTAZ_MARKETING_HOST")]
    marketing_host: Option<String>,
    #[env("ACTAZ_MARKETING_ORIGIN")]
    marketing_origin: Option<String>,
    #[env("ACTAZ_MARKETING_ALLOW_INDEXING")]
    marketing_allow_indexing: Option<bool>,
    /// Search Console HTML-tag token; the marketing pages emit it only when set.
    #[env("ACTAZ_GOOGLE_SITE_VERIFICATION")]
    google_site_verification: Option<String>,
}

impl Site {
    pub fn uses_fake_payment_provider(&self) -> bool {
        matches!(self.environment, Environment::Local | Environment::Testing)
    }

    pub fn development_fallback_slug(&self) -> Option<&str> {
        matches!(self.environment, Environment::Local | Environment::Testing).then_some(&self.default_firm_slug)
    }

    /// Configured marketing hostname (lowercase, without port or trailing dot), if any.
    pub fn marketing_host(&self) -> Option<String> {
        self.marketing_host.as_deref().and_then(normalize_host)
    }

    /// Returns true when the incoming request `Host` matches `ACTAZ_MARKETING_HOST`.
    pub fn is_marketing_host(&self, raw_host: &str) -> bool {
        let Some(expected) = self.marketing_host() else {
            return false;
        };
        normalize_host(raw_host).is_some_and(|incoming| incoming == expected)
    }

    /// True for `www.<marketing host>`, which must redirect to the canonical origin.
    pub fn is_marketing_www_host(&self, raw_host: &str) -> bool {
        let Some(expected) = self.marketing_host() else {
            return false;
        };
        normalize_host(raw_host).is_some_and(|incoming| incoming.strip_prefix("www.") == Some(expected.as_str()))
    }

    /// Search Console verification token, if configured.
    pub fn google_site_verification(&self) -> Option<&str> {
        self.google_site_verification
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }

    /// Canonical origin for the marketing site (no trailing slash).
    /// Prefers `ACTAZ_MARKETING_ORIGIN`, falling back to `https://{marketing_host}`.
    pub fn marketing_origin(&self) -> Option<String> {
        if let Some(origin) = self
            .marketing_origin
            .as_deref()
            .map(|value| value.trim().trim_end_matches('/'))
            .filter(|value| !value.is_empty())
        {
            return Some(origin.to_owned());
        }
        self.marketing_host().map(|host| format!("https://{host}"))
    }

    /// Whether search engines may index the marketing host.
    /// Defaults to `true` only when `APP_ENV=production`, `false` otherwise.
    pub fn marketing_allow_indexing(&self) -> bool {
        self.marketing_allow_indexing
            .unwrap_or(self.environment == Environment::Production)
    }
}

/// A host name in the form that `firms.domain` stores: lowercase, without port or trailing dot.
pub fn normalize_host(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let without_port = if let Some(rest) = trimmed.strip_prefix('[') {
        rest.split_once(']').map(|(host, _)| host).unwrap_or(trimmed)
    } else {
        trimmed.split_once(':').map(|(host, _)| host).unwrap_or(trimmed)
    };
    let normalized = without_port.trim_end_matches('.').to_ascii_lowercase();
    (!normalized.is_empty()).then_some(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site_with(env: Environment, host: Option<&str>, origin: Option<&str>, allow: Option<bool>) -> Site {
        Site {
            environment: env,
            default_firm_slug: "gammaro-goncalves".to_owned(),
            marketing_host: host.map(str::to_owned),
            marketing_origin: origin.map(str::to_owned),
            marketing_allow_indexing: allow,
            google_site_verification: None,
        }
    }

    #[test]
    fn normalizes_marketing_host_and_matches_case_insensitively() {
        let site = site_with(Environment::Testing, Some("  ActaZ.Com.Br:443. "), None, None);
        assert_eq!(site.marketing_host().as_deref(), Some("actaz.com.br"));
        assert!(site.is_marketing_host("actaz.com.br"));
        assert!(site.is_marketing_host("ACTAZ.COM.BR:8080"));
        assert!(site.is_marketing_host("actaz.com.br."));
        assert!(!site.is_marketing_host("www.actaz.com.br"));
        assert!(!site.is_marketing_host("localhost"));
    }

    #[test]
    fn matches_only_the_www_alias_of_the_marketing_host() {
        let site = site_with(Environment::Testing, Some("actaz.com.br"), None, None);
        assert!(site.is_marketing_www_host("www.actaz.com.br"));
        assert!(site.is_marketing_www_host("WWW.ActaZ.com.br:443"));
        assert!(!site.is_marketing_www_host("actaz.com.br"));
        assert!(!site.is_marketing_www_host("www.other.com.br"));
        assert!(!site_with(Environment::Testing, None, None, None).is_marketing_www_host("www.actaz.com.br"));
    }

    #[test]
    fn blank_marketing_host_never_matches() {
        let site = site_with(Environment::Testing, Some("   "), None, None);
        assert!(site.marketing_host().is_none());
        assert!(!site.is_marketing_host("actaz.com.br"));
        assert!(!site.is_marketing_host(""));
    }

    #[test]
    fn marketing_origin_prefers_explicit_env_without_trailing_slash() {
        let explicit = site_with(
            Environment::Production,
            Some("actaz.com.br"),
            Some("https://staging.actaz.com.br///"),
            None,
        );
        assert_eq!(
            explicit.marketing_origin().as_deref(),
            Some("https://staging.actaz.com.br")
        );

        let derived = site_with(Environment::Production, Some("actaz.com.br"), Some("  "), None);
        assert_eq!(derived.marketing_origin().as_deref(), Some("https://actaz.com.br"));
    }

    #[test]
    fn indexing_defaults_to_true_only_in_production() {
        assert!(site_with(Environment::Production, Some("actaz.com.br"), None, None).marketing_allow_indexing());
        assert!(!site_with(Environment::Local, Some("actaz.com.br"), None, None).marketing_allow_indexing());
        assert!(!site_with(Environment::Testing, Some("actaz.com.br"), None, None).marketing_allow_indexing());
        assert!(site_with(Environment::Testing, Some("actaz.com.br"), None, Some(true)).marketing_allow_indexing());
        assert!(
            !site_with(Environment::Production, Some("actaz.com.br"), None, Some(false)).marketing_allow_indexing()
        );
    }
}

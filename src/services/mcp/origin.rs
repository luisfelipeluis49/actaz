//! Strict `Origin` validation for `POST /mcp` to block browser CSRF and DNS-rebinding attacks (#397, ADR 0084).

#[derive(Clone, Debug, PartialEq, Eq)]
struct NormalizedOrigin {
    scheme: String,
    host: String,
    port: u16,
}

/// Validates an incoming `Origin` header against `app_url` and optional comma-separated `extra_allowed` origins.
/// Requests with no `Origin` header (CLI and desktop MCP clients) are permitted.
pub fn is_origin_allowed(origin_header: Option<&str>, app_url: &str, extra_allowed: &str) -> bool {
    let Some(raw_origin) = origin_header else {
        return true;
    };
    let Some(incoming) = parse_exact_origin(raw_origin) else {
        return false;
    };
    allowed_origins(app_url, extra_allowed)
        .into_iter()
        .any(|allowed| allowed == incoming)
}

fn allowed_origins(app_url: &str, extra_allowed: &str) -> Vec<NormalizedOrigin> {
    let mut out = Vec::new();
    if let Some(origin) = parse_url_origin(app_url) {
        out.push(origin);
    }
    for candidate in extra_allowed.split(',') {
        if let Some(origin) = parse_exact_origin(candidate) {
            out.push(origin);
        }
    }
    out
}

/// Parses an HTTP `Origin` header (`scheme://host[:port]`, no path/query/fragment/userinfo).
fn parse_exact_origin(raw: &str) -> Option<NormalizedOrigin> {
    let trimmed = raw.trim();
    let (scheme, rest) = split_scheme(trimmed)?;
    if rest.contains(['/', '?', '#', '@']) {
        return None;
    }
    parse_authority(scheme, rest)
}

/// Extracts `scheme://host[:port]` from a configured URL like `APP_URL`.
fn parse_url_origin(raw: &str) -> Option<NormalizedOrigin> {
    let trimmed = raw.trim();
    let (scheme, rest) = split_scheme(trimmed)?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains('@') {
        return None;
    }
    parse_authority(scheme, authority)
}

fn split_scheme(raw: &str) -> Option<(String, &str)> {
    let (scheme, rest) = raw.split_once("://")?;
    let lower = scheme.to_ascii_lowercase();
    if lower != "http" && lower != "https" {
        return None;
    }
    Some((lower, rest))
}

fn parse_authority(scheme: String, authority: &str) -> Option<NormalizedOrigin> {
    if authority.is_empty() || authority.chars().any(char::is_whitespace) {
        return None;
    }
    let default_port = if scheme == "https" { 443 } else { 80 };
    let (host, port) = split_host_port(authority, default_port)?;
    if host.is_empty() {
        return None;
    }
    Some(NormalizedOrigin {
        scheme,
        host: host.to_ascii_lowercase(),
        port,
    })
}

fn split_host_port(authority: &str, default_port: u16) -> Option<(&str, u16)> {
    if let Some(rest) = authority.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        if after.is_empty() {
            return Some((host, default_port));
        }
        let port = after.strip_prefix(':')?.parse::<u16>().ok()?;
        return (port > 0).then_some((host, port));
    }
    let Some((host, port_str)) = authority.split_once(':') else {
        return Some((authority, default_port));
    };
    if port_str.contains(':') {
        return None;
    }
    let port = port_str.parse::<u16>().ok()?;
    (port > 0).then_some((host, port))
}

#[cfg(test)]
mod tests {
    use super::is_origin_allowed;

    #[test]
    fn allows_absent_origin_for_desktop_and_cli_clients() {
        assert!(is_origin_allowed(None, "https://app.actaz.com.br", ""));
    }

    #[test]
    fn allows_exact_app_url_and_default_port_normalization() {
        assert!(is_origin_allowed(
            Some("https://app.actaz.com.br"),
            "https://app.actaz.com.br/erp",
            "",
        ));
        assert!(is_origin_allowed(
            Some("https://app.actaz.com.br:443"),
            "https://app.actaz.com.br",
            "",
        ));
        assert!(is_origin_allowed(
            Some("http://localhost:8000"),
            "http://localhost:8000",
            "",
        ));
    }

    #[test]
    fn rejects_foreign_malformed_and_null_origins() {
        for bad in [
            "https://evil.example",
            "https://app.actaz.com.br.evil.example",
            "http://app.actaz.com.br",
            "https://app.actaz.com.br:8443",
            "https://app.actaz.com.br/path",
            "https://user@app.actaz.com.br",
            "null",
            "",
        ] {
            assert!(
                !is_origin_allowed(Some(bad), "https://app.actaz.com.br", ""),
                "expected {bad:?} to be rejected"
            );
        }
    }

    #[test]
    fn supports_explicit_allowlist_entries() {
        assert!(is_origin_allowed(
            Some("https://claude.ai"),
            "https://app.actaz.com.br",
            "https://claude.ai, https://studio.example:8443",
        ));
    }
}

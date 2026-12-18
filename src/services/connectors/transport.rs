use std::collections::HashMap;
use std::net::IpAddr;
use std::time::Duration;

use laravel::http::client::reqwest::Url;
use laravel::http::client::reqwest::redirect::Policy;

use super::{
    ConnectorError, ConnectorFuture, ConnectorHttpMethod, ConnectorHttpRequest, ConnectorHttpResponse,
    ConnectorTransport,
};

const MAX_REDIRECT_HOPS: usize = 3;

const ALLOWED_REDIRECT_SUFFIXES: [&str; 6] = [
    ".sharepoint.com",
    ".1drv.com",
    ".microsoftpersonalcontent.com",
    ".onedrive.com",
    ".office.net",
    ".svc.ms",
];

pub fn is_allowed_redirect_host(host: &str) -> bool {
    let normalized = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if normalized.is_empty() {
        return false;
    }
    let bare = normalized.trim_start_matches('[').trim_end_matches(']');
    if bare.parse::<IpAddr>().is_ok() {
        return false;
    }
    if normalized == "localhost"
        || normalized.ends_with(".localhost")
        || normalized.ends_with(".local")
        || normalized.ends_with(".internal")
        || !normalized.contains('.')
    {
        return false;
    }
    normalized == "graph.microsoft.com"
        || ALLOWED_REDIRECT_SUFFIXES
            .iter()
            .any(|suffix| normalized.len() > suffix.len() && normalized.ends_with(suffix))
}

/// Validates a redirect hop: max 3 hops, HTTPS-only, allowlisted Microsoft host, no IP/loopback/private hosts.
/// Returns `(resolved_url, same_origin)` so callers can strip `Authorization` on cross-host redirects.
pub fn validate_redirect_target(
    current_url: &str,
    location: &str,
    hop_count: usize,
) -> Result<(String, bool), ConnectorError> {
    if hop_count >= MAX_REDIRECT_HOPS {
        return Err(ConnectorError::Transport(
            "limite de redirecionamentos excedido".to_string(),
        ));
    }
    let current = Url::parse(current_url)
        .map_err(|_| ConnectorError::Transport("URL atual inválida no redirecionamento".to_string()))?;
    let next = current
        .join(location)
        .map_err(|_| ConnectorError::Transport("URL de redirecionamento inválida".to_string()))?;
    if next.scheme() != "https" {
        return Err(ConnectorError::Transport(
            "redirecionamento bloqueado: apenas HTTPS é permitido".to_string(),
        ));
    }
    let Some(host) = next.host_str() else {
        return Err(ConnectorError::Transport(
            "redirecionamento bloqueado: host ausente".to_string(),
        ));
    };
    if !is_allowed_redirect_host(host) {
        return Err(ConnectorError::Transport(format!(
            "redirecionamento bloqueado para host não permitido: {host}"
        )));
    }
    let same_origin = current.scheme() == next.scheme()
        && current.host_str().map(str::to_ascii_lowercase) == Some(host.to_ascii_lowercase())
        && current.port_or_known_default() == next.port_or_known_default();
    Ok((next.to_string(), same_origin))
}

#[derive(Clone, Default)]
pub struct ReqwestConnectorTransport;

impl ConnectorTransport for ReqwestConnectorTransport {
    fn send<'a>(
        &'a self,
        request: ConnectorHttpRequest,
    ) -> ConnectorFuture<'a, Result<ConnectorHttpResponse, ConnectorError>> {
        Box::pin(async move {
            let client = laravel::http::client::reqwest::Client::builder()
                .redirect(Policy::none())
                .timeout(Duration::from_secs(20))
                .build()
                .map_err(|_| ConnectorError::Transport("erro ao inicializar cliente HTTP".to_string()))?;

            let mut current_url = request.url;
            let mut current_headers = request.headers;

            for hop in 0..=MAX_REDIRECT_HOPS {
                let mut builder = match request.method {
                    ConnectorHttpMethod::Get => client.get(&current_url),
                    ConnectorHttpMethod::Post => client.post(&current_url),
                };
                for (name, value) in &current_headers {
                    builder = builder.header(name, value);
                }
                if let Some(form) = &request.form_body {
                    let encoded = form
                        .iter()
                        .map(|(k, v)| format!("{}={}", form_url_encode(k), form_url_encode(v)))
                        .collect::<Vec<_>>()
                        .join("&");
                    builder = builder
                        .header("content-type", "application/x-www-form-urlencoded")
                        .body(encoded);
                }

                let mut response = builder.send().await.map_err(|err| {
                    ConnectorError::Transport(
                        if err.is_timeout() {
                            "tempo esgotado"
                        } else {
                            "erro de rede"
                        }
                        .to_string(),
                    )
                })?;

                let status = response.status().as_u16();
                if request.method == ConnectorHttpMethod::Get && matches!(status, 301 | 302 | 303 | 307 | 308) {
                    let location = response
                        .headers()
                        .get("location")
                        .and_then(|v| v.to_str().ok())
                        .ok_or_else(|| {
                            ConnectorError::Transport("redirecionamento sem cabeçalho Location".to_string())
                        })?;
                    let (next_url, same_origin) = validate_redirect_target(&current_url, location, hop)?;
                    if !same_origin {
                        current_headers.retain(|(name, _)| !name.eq_ignore_ascii_case("authorization"));
                    }
                    current_url = next_url;
                    continue;
                }

                if let Some(len) = response.content_length()
                    && len as usize > request.max_response_bytes
                {
                    return Err(ConnectorError::TooLarge);
                }

                let mut headers = HashMap::new();
                for (name, value) in response.headers() {
                    if let Ok(val) = value.to_str() {
                        headers.insert(name.as_str().to_ascii_lowercase(), val.to_string());
                    }
                }

                let mut body = Vec::new();
                while let Some(chunk) = response
                    .chunk()
                    .await
                    .map_err(|_| ConnectorError::Transport("erro ao ler resposta".to_string()))?
                {
                    if body.len().saturating_add(chunk.len()) > request.max_response_bytes {
                        return Err(ConnectorError::TooLarge);
                    }
                    body.extend_from_slice(&chunk);
                }

                return Ok(ConnectorHttpResponse { status, headers, body });
            }

            Err(ConnectorError::Transport(
                "limite de redirecionamentos excedido".to_string(),
            ))
        })
    }
}

fn form_url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Fail-closed transport used by default in `APP_ENV=testing` so tests never reach the network.
#[derive(Clone, Default)]
pub struct NoNetworkConnectorTransport;

impl ConnectorTransport for NoNetworkConnectorTransport {
    fn send<'a>(
        &'a self,
        _request: ConnectorHttpRequest,
    ) -> ConnectorFuture<'a, Result<ConnectorHttpResponse, ConnectorError>> {
        Box::pin(async {
            Err(ConnectorError::Transport(
                "acesso à rede bloqueado em ambiente de teste".to_string(),
            ))
        })
    }
}

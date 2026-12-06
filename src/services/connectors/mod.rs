//! External document connectors (Microsoft 365 OneDrive/SharePoint, future DMS) (#58, ADR 0053).

pub mod microsoft;
pub mod oauth;
pub mod rotation;

use std::collections::HashMap;
use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use laravel::http::client::reqwest::Url;
use laravel::http::client::reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};

use crate::config::services::MicrosoftConnector;
use crate::models::Firm;

pub type ConnectorFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub fn effective_microsoft_enabled(config: &MicrosoftConnector, firm: Option<&Firm>) -> bool {
    config.is_configured()
        && firm
            .and_then(|f| f.public_site_identity.as_ref())
            .is_some_and(|identity| identity.microsoft_connector_is_enabled())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectorError {
    NotConfigured,
    ReconnectRequired,
    InvalidState,
    TooLarge,
    Unauthorized,
    NotFound,
    Transport(String),
    InvalidResponse(String),
}

impl std::fmt::Display for ConnectorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotConfigured => write!(f, "Conector Microsoft 365 não configurado."),
            Self::ReconnectRequired => write!(f, "Conexão expirada ou revogada. É necessário reconectar."),
            Self::InvalidState => write!(f, "Estado OAuth inválido ou expirado."),
            Self::TooLarge => write!(f, "O arquivo excede o limite de 10 MB do Cofre."),
            Self::Unauthorized => write!(f, "Acesso não autorizado no conector externo."),
            Self::NotFound => write!(f, "Arquivo ou pasta não encontrado na origem externa."),
            Self::Transport(msg) => write!(f, "Falha de comunicação com o provedor externo: {msg}"),
            Self::InvalidResponse(msg) => write!(f, "Resposta inválida do provedor externo: {msg}"),
        }
    }
}

impl std::error::Error for ConnectorError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectorHttpMethod {
    Get,
    Post,
}

#[derive(Clone, Debug)]
pub struct ConnectorHttpRequest {
    pub method: ConnectorHttpMethod,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub form_body: Option<Vec<(String, String)>>,
    pub max_response_bytes: usize,
}

#[derive(Clone, Debug)]
pub struct ConnectorHttpResponse {
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

pub trait ConnectorTransport: Send + Sync {
    fn send<'a>(
        &'a self,
        request: ConnectorHttpRequest,
    ) -> ConnectorFuture<'a, Result<ConnectorHttpResponse, ConnectorError>>;
}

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalDrive {
    pub id: String,
    pub name: String,
    pub drive_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalItem {
    pub drive_id: String,
    pub item_id: String,
    pub name: String,
    pub path: String,
    pub is_folder: bool,
    pub mime_type: Option<String>,
    pub size_bytes: Option<i64>,
    pub etag: Option<String>,
    pub modified_at: Option<String>,
}

/// Provider-neutral interface for external document sources (Microsoft 365, future iManage/NetDocuments).
pub trait DocumentConnector: Send + Sync {
    fn list_drives<'a>(
        &'a self,
        access_token: &'a str,
    ) -> ConnectorFuture<'a, Result<Vec<ExternalDrive>, ConnectorError>>;

    fn list_items<'a>(
        &'a self,
        access_token: &'a str,
        drive_id: Option<&'a str>,
        folder_id: Option<&'a str>,
        query: Option<&'a str>,
    ) -> ConnectorFuture<'a, Result<Vec<ExternalItem>, ConnectorError>>;

    fn get_item<'a>(
        &'a self,
        access_token: &'a str,
        drive_id: &'a str,
        item_id: &'a str,
    ) -> ConnectorFuture<'a, Result<ExternalItem, ConnectorError>>;

    fn download_bytes<'a>(
        &'a self,
        access_token: &'a str,
        drive_id: &'a str,
        item_id: &'a str,
        max_bytes: usize,
    ) -> ConnectorFuture<'a, Result<Vec<u8>, ConnectorError>>;
}

/// Scripted fake transport for offline tests. Any unmatched request fails closed.
#[derive(Clone, Default)]
pub struct FakeConnectorTransport {
    routes: Arc<Mutex<Vec<FakeRoute>>>,
    pub calls: Arc<Mutex<Vec<(String, String)>>>,
}

struct FakeRoute {
    method: ConnectorHttpMethod,
    url_prefix: String,
    response: Result<ConnectorHttpResponse, ConnectorError>,
}

impl FakeConnectorTransport {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_json(
        &self,
        method: ConnectorHttpMethod,
        url_prefix: impl Into<String>,
        status: u16,
        body: serde_json::Value,
    ) {
        self.routes.lock().expect("lock routes").push(FakeRoute {
            method,
            url_prefix: url_prefix.into(),
            response: Ok(ConnectorHttpResponse {
                status,
                headers: HashMap::new(),
                body: serde_json::to_vec(&body).expect("serialize fake json"),
            }),
        });
    }

    pub fn push_bytes(&self, method: ConnectorHttpMethod, url_prefix: impl Into<String>, status: u16, body: Vec<u8>) {
        self.routes.lock().expect("lock routes").push(FakeRoute {
            method,
            url_prefix: url_prefix.into(),
            response: Ok(ConnectorHttpResponse {
                status,
                headers: HashMap::new(),
                body,
            }),
        });
    }

    pub fn push_error(&self, method: ConnectorHttpMethod, url_prefix: impl Into<String>, err: ConnectorError) {
        self.routes.lock().expect("lock routes").push(FakeRoute {
            method,
            url_prefix: url_prefix.into(),
            response: Err(err),
        });
    }
}

impl ConnectorTransport for FakeConnectorTransport {
    fn send<'a>(
        &'a self,
        request: ConnectorHttpRequest,
    ) -> ConnectorFuture<'a, Result<ConnectorHttpResponse, ConnectorError>> {
        Box::pin(async move {
            let method_str = match request.method {
                ConnectorHttpMethod::Get => "GET",
                ConnectorHttpMethod::Post => "POST",
            };
            self.calls
                .lock()
                .expect("lock calls")
                .push((method_str.to_string(), request.url.clone()));

            let mut routes = self.routes.lock().expect("lock routes");
            if let Some(pos) = routes
                .iter()
                .position(|r| r.method == request.method && request.url.starts_with(&r.url_prefix))
            {
                let route = routes.remove(pos);
                match route.response {
                    Ok(resp) if resp.body.len() > request.max_response_bytes => Err(ConnectorError::TooLarge),
                    other => other,
                }
            } else {
                Err(ConnectorError::Transport(format!(
                    "rota fake não configurada para {method_str} {}",
                    request.url
                )))
            }
        })
    }
}

pub type FakeContentsMap = HashMap<(String, String), Vec<u8>>;

/// In-memory fake `DocumentConnector` for unit tests.
#[derive(Clone, Default)]
pub struct FakeDocumentConnector {
    pub drives: Arc<Mutex<Vec<ExternalDrive>>>,
    pub items: Arc<Mutex<Vec<ExternalItem>>>,
    pub contents: Arc<Mutex<FakeContentsMap>>,
}

impl FakeDocumentConnector {
    pub fn new() -> Self {
        Self::default()
    }
}

impl DocumentConnector for FakeDocumentConnector {
    fn list_drives<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> ConnectorFuture<'a, Result<Vec<ExternalDrive>, ConnectorError>> {
        Box::pin(async move { Ok(self.drives.lock().expect("lock drives").clone()) })
    }

    fn list_items<'a>(
        &'a self,
        _access_token: &'a str,
        drive_id: Option<&'a str>,
        _folder_id: Option<&'a str>,
        query: Option<&'a str>,
    ) -> ConnectorFuture<'a, Result<Vec<ExternalItem>, ConnectorError>> {
        Box::pin(async move {
            let items = self.items.lock().expect("lock items");
            let q = query.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty());
            Ok(items
                .iter()
                .filter(|item| drive_id.is_none_or(|d| item.drive_id == d))
                .filter(|item| q.as_ref().is_none_or(|q| item.name.to_lowercase().contains(q)))
                .cloned()
                .collect())
        })
    }

    fn get_item<'a>(
        &'a self,
        _access_token: &'a str,
        drive_id: &'a str,
        item_id: &'a str,
    ) -> ConnectorFuture<'a, Result<ExternalItem, ConnectorError>> {
        Box::pin(async move {
            self.items
                .lock()
                .expect("lock items")
                .iter()
                .find(|item| item.drive_id == drive_id && item.item_id == item_id)
                .cloned()
                .ok_or(ConnectorError::NotFound)
        })
    }

    fn download_bytes<'a>(
        &'a self,
        _access_token: &'a str,
        drive_id: &'a str,
        item_id: &'a str,
        max_bytes: usize,
    ) -> ConnectorFuture<'a, Result<Vec<u8>, ConnectorError>> {
        Box::pin(async move {
            let bytes = self
                .contents
                .lock()
                .expect("lock contents")
                .get(&(drive_id.to_string(), item_id.to_string()))
                .cloned()
                .ok_or(ConnectorError::NotFound)?;
            if bytes.len() > max_bytes {
                return Err(ConnectorError::TooLarge);
            }
            Ok(bytes)
        })
    }
}

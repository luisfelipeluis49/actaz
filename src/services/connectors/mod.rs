//! External document connectors (Microsoft 365 OneDrive/SharePoint, future DMS) (#58, ADR 0053).

pub mod microsoft;
pub mod oauth;
pub mod rotation;

mod fake;
mod transport;

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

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

pub use fake::{FakeConnectorTransport, FakeContentsMap, FakeDocumentConnector};
pub use transport::{
    NoNetworkConnectorTransport, ReqwestConnectorTransport, is_allowed_redirect_host, validate_redirect_target,
};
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

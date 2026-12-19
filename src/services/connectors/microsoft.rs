//! Microsoft Graph & Entra ID OAuth 2.0 client (#58, ADR 0053).

use std::sync::Arc;

use serde::Deserialize;

use crate::config::services::MicrosoftConnector;

use super::{
    ConnectorError, ConnectorFuture, ConnectorHttpMethod, ConnectorHttpRequest, ConnectorTransport, DocumentConnector,
    ExternalDrive, ExternalItem,
};

pub const MICROSOFT_SCOPES: &str = "Files.Read.All Sites.Read.All offline_access User.Read";
const GRAPH_BASE: &str = "https://graph.microsoft.com/v1.0";
const MAX_METADATA_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct OAuthTokenResponse {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in_secs: i64,
    pub scope: String,
}

#[derive(Deserialize)]
struct GraphTokenPayload {
    access_token: Option<String>,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
    scope: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

#[derive(Deserialize)]
struct GraphDriveList {
    #[serde(default)]
    value: Vec<GraphDrive>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphDrive {
    id: String,
    name: Option<String>,
    drive_type: Option<String>,
}

#[derive(Deserialize)]
struct GraphItemList {
    #[serde(default)]
    value: Vec<GraphDriveItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphDriveItem {
    id: String,
    name: Option<String>,
    e_tag: Option<String>,
    size: Option<i64>,
    last_modified_date_time: Option<String>,
    folder: Option<serde_json::Value>,
    file: Option<GraphFileFacet>,
    parent_reference: Option<GraphParentReference>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphFileFacet {
    mime_type: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphParentReference {
    drive_id: Option<String>,
    path: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphUser {
    display_name: Option<String>,
    mail: Option<String>,
    user_principal_name: Option<String>,
}

pub fn authorize_url(
    config: &MicrosoftConnector,
    redirect_uri: &str,
    state: &str,
    code_challenge: &str,
) -> Result<String, ConnectorError> {
    let client_id = config
        .client_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or(ConnectorError::NotConfigured)?;
    let tenant = url_encode(config.tenant());
    Ok(format!(
        "https://login.microsoftonline.com/{tenant}/oauth2/v2.0/authorize?\
         client_id={}&response_type=code&redirect_uri={}&response_mode=query&\
         scope={}&state={}&code_challenge={}&code_challenge_method=S256",
        url_encode(client_id),
        url_encode(redirect_uri),
        url_encode(MICROSOFT_SCOPES),
        url_encode(state),
        url_encode(code_challenge),
    ))
}

pub async fn exchange_code(
    transport: &dyn ConnectorTransport,
    config: &MicrosoftConnector,
    redirect_uri: &str,
    code: &str,
    code_verifier: &str,
) -> Result<OAuthTokenResponse, ConnectorError> {
    let client_id = config
        .client_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or(ConnectorError::NotConfigured)?;
    let client_secret = config
        .client_secret
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or(ConnectorError::NotConfigured)?;
    let tenant = url_encode(config.tenant());
    let url = format!("https://login.microsoftonline.com/{tenant}/oauth2/v2.0/token");

    let form_body = vec![
        ("client_id".to_string(), client_id.to_string()),
        ("client_secret".to_string(), client_secret.to_string()),
        ("grant_type".to_string(), "authorization_code".to_string()),
        ("code".to_string(), code.to_string()),
        ("redirect_uri".to_string(), redirect_uri.to_string()),
        ("code_verifier".to_string(), code_verifier.to_string()),
        ("scope".to_string(), MICROSOFT_SCOPES.to_string()),
    ];

    post_token_request(transport, url, form_body).await
}

pub async fn refresh_access_token(
    transport: &dyn ConnectorTransport,
    config: &MicrosoftConnector,
    refresh_token: &str,
) -> Result<OAuthTokenResponse, ConnectorError> {
    let client_id = config
        .client_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or(ConnectorError::NotConfigured)?;
    let client_secret = config
        .client_secret
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or(ConnectorError::NotConfigured)?;
    let tenant = url_encode(config.tenant());
    let url = format!("https://login.microsoftonline.com/{tenant}/oauth2/v2.0/token");

    let form_body = vec![
        ("client_id".to_string(), client_id.to_string()),
        ("client_secret".to_string(), client_secret.to_string()),
        ("grant_type".to_string(), "refresh_token".to_string()),
        ("refresh_token".to_string(), refresh_token.to_string()),
        ("scope".to_string(), MICROSOFT_SCOPES.to_string()),
    ];

    post_token_request(transport, url, form_body).await
}

async fn post_token_request(
    transport: &dyn ConnectorTransport,
    url: String,
    form_body: Vec<(String, String)>,
) -> Result<OAuthTokenResponse, ConnectorError> {
    let resp = transport
        .send(ConnectorHttpRequest {
            method: ConnectorHttpMethod::Post,
            url,
            headers: vec![("accept".to_string(), "application/json".to_string())],
            form_body: Some(form_body),
            max_response_bytes: MAX_METADATA_BYTES,
        })
        .await?;

    let payload: GraphTokenPayload = serde_json::from_slice(&resp.body)
        .map_err(|_| ConnectorError::InvalidResponse("JSON de token inválido".to_string()))?;
    token_from_payload(payload, resp.status)
}

fn token_from_payload(payload: GraphTokenPayload, status: u16) -> Result<OAuthTokenResponse, ConnectorError> {
    if let Some(err) = payload.error.as_deref() {
        if err == "invalid_grant" || err == "interaction_required" {
            return Err(ConnectorError::ReconnectRequired);
        }
        let desc = payload.error_description.unwrap_or_else(|| err.to_string());
        return Err(ConnectorError::InvalidResponse(desc));
    }
    if status >= 400 {
        return Err(if status == 401 {
            ConnectorError::ReconnectRequired
        } else {
            ConnectorError::InvalidResponse(format!("HTTP {status}"))
        });
    }
    let access_token = payload
        .access_token
        .filter(|t| !t.is_empty())
        .ok_or_else(|| ConnectorError::InvalidResponse("access_token ausente".to_string()))?;

    Ok(OAuthTokenResponse {
        access_token,
        refresh_token: payload.refresh_token.filter(|t| !t.is_empty()),
        expires_in_secs: payload.expires_in.unwrap_or(3600).max(60),
        scope: payload.scope.unwrap_or_else(|| MICROSOFT_SCOPES.to_string()),
    })
}

pub async fn fetch_user_label(
    transport: &dyn ConnectorTransport,
    access_token: &str,
) -> Result<Option<String>, ConnectorError> {
    let resp = transport
        .send(ConnectorHttpRequest {
            method: ConnectorHttpMethod::Get,
            url: format!("{GRAPH_BASE}/me?$select=displayName,mail,userPrincipalName"),
            headers: vec![
                ("authorization".to_string(), format!("Bearer {access_token}")),
                ("accept".to_string(), "application/json".to_string()),
            ],
            form_body: None,
            max_response_bytes: MAX_METADATA_BYTES,
        })
        .await?;

    if resp.status >= 400 {
        return Ok(None);
    }

    let user: GraphUser = serde_json::from_slice(&resp.body)
        .map_err(|_| ConnectorError::InvalidResponse("perfil /me inválido".to_string()))?;
    let email = user.mail.or(user.user_principal_name);
    let label = match (user.display_name, email) {
        (Some(name), Some(mail)) if !name.trim().is_empty() && !mail.trim().is_empty() => {
            Some(format!("{name} ({mail})"))
        }
        (Some(name), _) if !name.trim().is_empty() => Some(name),
        (_, Some(mail)) if !mail.trim().is_empty() => Some(mail),
        _ => None,
    };
    Ok(label)
}

#[derive(Clone)]
pub struct MicrosoftGraphConnector {
    transport: Arc<dyn ConnectorTransport>,
}

impl MicrosoftGraphConnector {
    pub fn new(transport: Arc<dyn ConnectorTransport>) -> Self {
        Self { transport }
    }

    async fn get_json(&self, access_token: &str, url: String) -> Result<Vec<u8>, ConnectorError> {
        let resp = self
            .transport
            .send(ConnectorHttpRequest {
                method: ConnectorHttpMethod::Get,
                url,
                headers: vec![
                    ("authorization".to_string(), format!("Bearer {access_token}")),
                    ("accept".to_string(), "application/json".to_string()),
                ],
                form_body: None,
                max_response_bytes: MAX_METADATA_BYTES,
            })
            .await?;

        match resp.status {
            200..=299 => Ok(resp.body),
            401 => Err(ConnectorError::Unauthorized),
            403 => Err(ConnectorError::Unauthorized),
            404 => Err(ConnectorError::NotFound),
            status => Err(ConnectorError::InvalidResponse(format!("Graph HTTP {status}"))),
        }
    }
}

impl DocumentConnector for MicrosoftGraphConnector {
    fn list_drives<'a>(
        &'a self,
        access_token: &'a str,
    ) -> ConnectorFuture<'a, Result<Vec<ExternalDrive>, ConnectorError>> {
        Box::pin(async move {
            let body = self
                .get_json(access_token, format!("{GRAPH_BASE}/me/drives?$top=50"))
                .await?;
            let list: GraphDriveList = serde_json::from_slice(&body)
                .map_err(|_| ConnectorError::InvalidResponse("lista de drives inválida".to_string()))?;
            Ok(list
                .value
                .into_iter()
                .map(|d| ExternalDrive {
                    id: d.id,
                    name: d.name.unwrap_or_else(|| "OneDrive".to_string()),
                    drive_type: d.drive_type.unwrap_or_else(|| "personal".to_string()),
                })
                .collect())
        })
    }

    fn list_items<'a>(
        &'a self,
        access_token: &'a str,
        drive_id: Option<&'a str>,
        folder_id: Option<&'a str>,
        query: Option<&'a str>,
    ) -> ConnectorFuture<'a, Result<Vec<ExternalItem>, ConnectorError>> {
        Box::pin(async move {
            let clean_query = query.map(str::trim).filter(|q| !q.is_empty());
            let clean_drive = drive_id.map(validate_graph_id).transpose()?;
            let clean_folder = folder_id.map(validate_graph_id).transpose()?;
            let url = items_url(clean_query, clean_drive, clean_folder);

            let body = self.get_json(access_token, url).await?;
            let list: GraphItemList = serde_json::from_slice(&body)
                .map_err(|_| ConnectorError::InvalidResponse("lista de itens inválida".to_string()))?;

            let fallback_drive = drive_id.unwrap_or("me").to_string();
            Ok(list
                .value
                .into_iter()
                .map(|item| map_graph_item(item, &fallback_drive))
                .collect())
        })
    }

    fn get_item<'a>(
        &'a self,
        access_token: &'a str,
        drive_id: &'a str,
        item_id: &'a str,
    ) -> ConnectorFuture<'a, Result<ExternalItem, ConnectorError>> {
        Box::pin(async move {
            let drive_id = validate_graph_id(drive_id)?;
            let item_id = validate_graph_id(item_id)?;
            let url = format!(
                "{GRAPH_BASE}/drives/{}/items/{}",
                url_encode(drive_id),
                url_encode(item_id)
            );
            let body = self.get_json(access_token, url).await?;
            let item: GraphDriveItem = serde_json::from_slice(&body)
                .map_err(|_| ConnectorError::InvalidResponse("item inválido".to_string()))?;
            Ok(map_graph_item(item, drive_id))
        })
    }

    fn download_bytes<'a>(
        &'a self,
        access_token: &'a str,
        drive_id: &'a str,
        item_id: &'a str,
        max_bytes: usize,
    ) -> ConnectorFuture<'a, Result<Vec<u8>, ConnectorError>> {
        Box::pin(async move {
            let drive_id = validate_graph_id(drive_id)?;
            let item_id = validate_graph_id(item_id)?;
            let url = format!(
                "{GRAPH_BASE}/drives/{}/items/{}/content",
                url_encode(drive_id),
                url_encode(item_id)
            );
            let resp = self
                .transport
                .send(ConnectorHttpRequest {
                    method: ConnectorHttpMethod::Get,
                    url,
                    headers: vec![("authorization".to_string(), format!("Bearer {access_token}"))],
                    form_body: None,
                    max_response_bytes: max_bytes,
                })
                .await?;

            match resp.status {
                200..=299 => Ok(resp.body),
                401 | 403 => Err(ConnectorError::Unauthorized),
                404 => Err(ConnectorError::NotFound),
                status => Err(ConnectorError::InvalidResponse(format!("Download HTTP {status}"))),
            }
        })
    }
}

/// Conservative allowlist (`^[A-Za-z0-9!_-]+$`, max 256 bytes) for Microsoft Graph drive/item IDs:
/// OneDrive Personal IDs use `[A-Za-z0-9!]` and SharePoint/OneDrive for Business IDs use URL-safe
/// base64 `[A-Za-z0-9!_-]`. Rejecting `.`, `/`, `\`, `%`, `?`, and `#` prevents `..` path
/// normalization and query/path injection even before URL encoding.
/// Graph URL for searching, or listing the children of, a drive folder.
fn items_url(query: Option<&str>, drive: Option<&str>, folder: Option<&str>) -> String {
    match (query, drive, folder) {
        (Some(q), Some(d), _) => {
            let escaped = url_encode(&q.replace('\'', "''"));
            format!(
                "{GRAPH_BASE}/drives/{}/root/search(q='{escaped}')?$top=50",
                url_encode(d)
            )
        }
        (Some(q), None, _) => {
            let escaped = url_encode(&q.replace('\'', "''"));
            format!("{GRAPH_BASE}/me/drive/root/search(q='{escaped}')?$top=50")
        }
        (None, Some(d), Some(f)) => {
            format!(
                "{GRAPH_BASE}/drives/{}/items/{}/children?$top=50",
                url_encode(d),
                url_encode(f)
            )
        }
        (None, Some(d), None) => {
            format!("{GRAPH_BASE}/drives/{}/root/children?$top=50", url_encode(d))
        }
        (None, None, Some(f)) => {
            format!("{GRAPH_BASE}/me/drive/items/{}/children?$top=50", url_encode(f))
        }
        (None, None, None) => format!("{GRAPH_BASE}/me/drive/root/children?$top=50"),
    }
}

fn validate_graph_id(raw: &str) -> Result<&str, ConnectorError> {
    if raw.is_empty()
        || raw.len() > 256
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'!' | b'_' | b'-'))
    {
        return Err(ConnectorError::InvalidResponse(
            "identificador de origem inválido".to_string(),
        ));
    }
    Ok(raw)
}

fn map_graph_item(item: GraphDriveItem, fallback_drive: &str) -> ExternalItem {
    let drive_id = item
        .parent_reference
        .as_ref()
        .and_then(|p| p.drive_id.clone())
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| fallback_drive.to_string());
    let name = item.name.unwrap_or_else(|| "Sem nome".to_string());
    let parent_path = item
        .parent_reference
        .as_ref()
        .and_then(|p| p.path.as_deref())
        .unwrap_or("/drive/root:");
    let clean_parent = parent_path
        .split_once(':')
        .map(|(_, rest)| rest)
        .unwrap_or(parent_path)
        .trim_end_matches('/');
    let path = if clean_parent.is_empty() {
        format!("/{name}")
    } else {
        format!("{clean_parent}/{name}")
    };

    ExternalItem {
        drive_id,
        item_id: item.id,
        name,
        path,
        is_folder: item.folder.is_some(),
        mime_type: item.file.and_then(|f| f.mime_type),
        size_bytes: item.size,
        etag: item.e_tag,
        modified_at: item.last_modified_date_time,
    }
}

fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

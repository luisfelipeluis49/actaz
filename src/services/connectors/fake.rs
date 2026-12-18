use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::{
    ConnectorError, ConnectorFuture, ConnectorHttpMethod, ConnectorHttpRequest, ConnectorHttpResponse,
    ConnectorTransport, DocumentConnector, ExternalDrive, ExternalItem,
};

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

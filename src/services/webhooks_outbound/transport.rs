use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use laravel::http::client::reqwest::redirect::Policy;

use super::ssrf::resolve_and_validate;

pub type WebhookFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct WebhookHttpRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

#[derive(Clone, Debug)]
pub struct WebhookHttpResponse {
    pub status: u16,
}

#[derive(Clone, Debug)]
pub struct WebhookTransportError(pub String);

pub trait WebhookTransport: Send + Sync {
    fn post<'a>(
        &'a self,
        request: WebhookHttpRequest,
    ) -> WebhookFuture<'a, Result<WebhookHttpResponse, WebhookTransportError>>;
}

#[derive(Clone, Default)]
pub struct ReqwestWebhookTransport;

impl WebhookTransport for ReqwestWebhookTransport {
    fn post<'a>(
        &'a self,
        request: WebhookHttpRequest,
    ) -> WebhookFuture<'a, Result<WebhookHttpResponse, WebhookTransportError>> {
        Box::pin(send_webhook(request))
    }
}

async fn send_webhook(request: WebhookHttpRequest) -> Result<WebhookHttpResponse, WebhookTransportError> {
    let (validated, addrs) = resolve_and_validate(&request.url)
        .await
        .map_err(WebhookTransportError)?;
    let client = laravel::http::client::reqwest::Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(10))
        .resolve_to_addrs(&validated.host, &addrs)
        .build()
        .map_err(|_| WebhookTransportError("erro ao inicializar cliente HTTP de webhook".to_string()))?;

    let mut builder = client.post(&validated.url).body(request.body);
    for (name, value) in &request.headers {
        builder = builder.header(name, value);
    }

    let response = builder.send().await.map_err(|err| {
        let reason = if err.is_timeout() {
            "tempo esgotado ao entregar webhook"
        } else {
            "erro de rede ao entregar webhook"
        };
        WebhookTransportError(reason.to_string())
    })?;

    let status = response.status().as_u16();
    if (300..400).contains(&status) {
        return Err(WebhookTransportError(
            "redirecionamento bloqueado em entrega de webhook".to_string(),
        ));
    }
    Ok(WebhookHttpResponse { status })
}

#[derive(Clone, Default)]
pub struct NoNetworkWebhookTransport;

impl WebhookTransport for NoNetworkWebhookTransport {
    fn post<'a>(
        &'a self,
        _request: WebhookHttpRequest,
    ) -> WebhookFuture<'a, Result<WebhookHttpResponse, WebhookTransportError>> {
        Box::pin(async {
            Err(WebhookTransportError(
                "acesso à rede bloqueado em ambiente de teste".to_string(),
            ))
        })
    }
}

#[derive(Clone, Default)]
pub struct WebhookTransportOverride(pub Arc<RwLock<Option<Arc<dyn WebhookTransport>>>>);

impl WebhookTransportOverride {
    pub fn set(&self, transport: Arc<dyn WebhookTransport>) {
        if let Ok(mut guard) = self.0.write() {
            *guard = Some(transport);
        }
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.0.write() {
            *guard = None;
        }
    }

    pub fn get(&self) -> Option<Arc<dyn WebhookTransport>> {
        self.0.read().ok().and_then(|g| g.clone())
    }
}

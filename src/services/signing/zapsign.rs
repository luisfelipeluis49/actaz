//! ZapSign adapter for the `Signer` abstraction (#67, ADR 0068). Thin by design: the endpoint shapes below are NOT yet
//! verified against a ZapSign sandbox (see the PR's known gaps), so every field is isolated here and nowhere else.
//! The bearer token is never logged, printed or stored in the database.

use std::time::Duration;

use base64::Engine as _;
use laravel::http::client::reqwest;
use laravel::http::client::reqwest::header::{AUTHORIZATION, HeaderValue};
use serde_json::{Value, json};

use super::{BoxFuture, OutboundDocument, ProviderState, Signer};

const TIMEOUT_SECS: u64 = 20;

pub struct ZapSignSigner {
    client: reqwest::Client,
    base_url: String,
    token: String,
}

impl ZapSignSigner {
    pub fn new(base_url: &str, token: &str) -> laravel::Result<Self> {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(TIMEOUT_SECS))
            .build()
            .map_err(|_| laravel::abort_with(500, "Failed to initialize signature HTTP client"))?;
        Ok(Self {
            client,
            base_url: base_url.trim_end_matches('/').to_string(),
            token: token.trim().to_string(),
        })
    }

    fn bearer(&self) -> laravel::Result<HeaderValue> {
        let mut value = HeaderValue::from_str(&format!("Bearer {}", self.token))
            .map_err(|_| laravel::abort_with(500, "Invalid signature provider token"))?;
        value.set_sensitive(true);
        Ok(value)
    }

    async fn create_document(&self, document: OutboundDocument<'_>) -> laravel::Result<String> {
        let body = json!({
            "name": document.external_ref,
            "external_id": document.external_ref,
            "lang": "pt-br",
            "base64_pdf": base64::engine::general_purpose::STANDARD.encode(document.pdf),
            "signers": document.signers.iter().map(|s| json!({
                "name": s.name,
                "email": s.email,
                "send_automatic_email": true,
            })).collect::<Vec<_>>(),
            "webhook_url": document.callback_url,
        });
        let response = self
            .client
            .post(format!("{}/api/v1/docs/", self.base_url))
            .header(AUTHORIZATION, self.bearer()?)
            .json(&body)
            .send()
            .await
            .map_err(|_| laravel::abort_with(502, "O provedor de assinatura não respondeu."))?;
        if !response.status().is_success() {
            return Err(laravel::abort_with(502, "O provedor de assinatura recusou o envio."));
        }
        let value: Value = response
            .json()
            .await
            .map_err(|_| laravel::abort_with(502, "Resposta inválida do provedor de assinatura."))?;
        value
            .get("token")
            .and_then(Value::as_str)
            .filter(|token| !token.is_empty() && token.len() <= 160)
            .map(str::to_string)
            .ok_or_else(|| laravel::abort_with(502, "Resposta inválida do provedor de assinatura."))
    }

    async fn fetch_state(&self, provider_ref: &str) -> laravel::Result<ProviderState> {
        let response = self
            .client
            .get(format!("{}/api/v1/docs/{provider_ref}/", self.base_url))
            .header(AUTHORIZATION, self.bearer()?)
            .send()
            .await
            .map_err(|_| laravel::abort_with(502, "O provedor de assinatura não respondeu."))?;
        if !response.status().is_success() {
            return Err(laravel::abort_with(502, "O provedor de assinatura não respondeu."));
        }
        let value: Value = response
            .json()
            .await
            .map_err(|_| laravel::abort_with(502, "Resposta inválida do provedor de assinatura."))?;
        match value.get("status").and_then(Value::as_str).unwrap_or_default() {
            "signed" | "completed" => {
                let Some(url) = value.get("signed_file").and_then(Value::as_str) else {
                    return Ok(ProviderState::Pending);
                };
                // The signed file URL is provider-issued; it is fetched without the bearer token and never followed
                // across redirects.
                let file = self
                    .client
                    .get(url)
                    .send()
                    .await
                    .map_err(|_| laravel::abort_with(502, "Não foi possível baixar o documento assinado."))?;
                if !file.status().is_success() {
                    return Err(laravel::abort_with(
                        502,
                        "Não foi possível baixar o documento assinado.",
                    ));
                }
                let bytes = file
                    .bytes()
                    .await
                    .map_err(|_| laravel::abort_with(502, "Não foi possível baixar o documento assinado."))?;
                Ok(ProviderState::Signed(bytes.to_vec()))
            }
            "refused" | "canceled" | "cancelled" => Ok(ProviderState::Refused),
            _ => Ok(ProviderState::Pending),
        }
    }
}

impl Signer for ZapSignSigner {
    fn provider(&self) -> &'static str {
        "zapsign"
    }

    fn send<'a>(&'a self, document: OutboundDocument<'a>) -> BoxFuture<'a, laravel::Result<String>> {
        Box::pin(self.create_document(document))
    }

    fn fetch<'a>(&'a self, provider_ref: &'a str) -> BoxFuture<'a, laravel::Result<ProviderState>> {
        Box::pin(self.fetch_state(provider_ref))
    }
}

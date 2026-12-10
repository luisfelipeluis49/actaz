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
/// The largest signed PDF accepted from the provider (25 MB).
pub const MAX_SIGNED_FILE_BYTES: usize = 25 * 1024 * 1024;

/// Hosts the signed file may come from: ZapSign itself and the S3 buckets it stores files in.
fn host_allowed(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    if host == "zapsign.com.br" || host.ends_with(".zapsign.com.br") {
        return true;
    }
    host.ends_with(".amazonaws.com")
        && (host.starts_with("s3.") || host.starts_with("s3-") || host.contains(".s3.") || host.contains(".s3-"))
}

/// `true` for an `https` URL with a domain host on the allowlist, no credentials and the default port.
pub fn signed_file_url_allowed(raw: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw) else {
        return false;
    };
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.domain().is_some_and(host_allowed)
}

/// Accumulates a streamed download and fails as soon as it passes the cap, so an oversized body is never held in memory.
pub struct ByteCap {
    limit: usize,
    bytes: Vec<u8>,
}

impl ByteCap {
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            bytes: Vec::new(),
        }
    }

    fn too_large() -> laravel::Error {
        laravel::abort_with(502, "O documento assinado excede o tamanho máximo permitido.")
    }

    /// The `Content-Length` the server announced.
    pub fn declare(&self, length: u64) -> laravel::Result<()> {
        if length > self.limit as u64 {
            return Err(Self::too_large());
        }
        Ok(())
    }

    pub fn push(&mut self, chunk: &[u8]) -> laravel::Result<()> {
        if self.bytes.len().saturating_add(chunk.len()) > self.limit {
            return Err(Self::too_large());
        }
        self.bytes.extend_from_slice(chunk);
        Ok(())
    }

    pub fn into_inner(self) -> Vec<u8> {
        self.bytes
    }
}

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
                // The signed file URL is provider-issued, but it is untrusted input: only https URLs on the ZapSign / S3
                // host allowlist are fetched, without the bearer token, never across redirects (the client's policy is
                // `none`), and at most `MAX_SIGNED_FILE_BYTES` are read.
                if !signed_file_url_allowed(url) {
                    return Err(laravel::abort_with(
                        502,
                        "Endereço do documento assinado não permitido.",
                    ));
                }
                let mut file = self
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
                let mut cap = ByteCap::new(MAX_SIGNED_FILE_BYTES);
                if let Some(length) = file.content_length() {
                    cap.declare(length)?;
                }
                while let Some(chunk) = file
                    .chunk()
                    .await
                    .map_err(|_| laravel::abort_with(502, "Não foi possível baixar o documento assinado."))?
                {
                    cap.push(&chunk)?;
                }
                Ok(ProviderState::Signed(cap.into_inner()))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_zapsign_and_s3_hosts_are_fetched() {
        for ok in [
            "https://zapsign.s3.amazonaws.com/signed/doc.pdf?X-Amz-Signature=abc",
            "https://s3.sa-east-1.amazonaws.com/bucket/doc.pdf",
            "https://bucket.s3.sa-east-1.amazonaws.com/doc.pdf",
            "https://app.zapsign.com.br/files/doc.pdf",
        ] {
            assert!(signed_file_url_allowed(ok), "{ok}");
        }
        for bad in [
            "http://zapsign.s3.amazonaws.com/doc.pdf",
            "https://evil.example.com/doc.pdf",
            "https://zapsign.com.br.evil.com/doc.pdf",
            "https://evilzapsign.com.br/doc.pdf",
            "https://ec2.amazonaws.com/doc.pdf",
            "https://169.254.169.254/latest/meta-data",
            "https://user:pass@app.zapsign.com.br/doc.pdf",
            "https://app.zapsign.com.br:8443/doc.pdf",
            "file:///etc/passwd",
            "not a url",
        ] {
            assert!(!signed_file_url_allowed(bad), "{bad}");
        }
    }

    #[test]
    fn download_stops_at_the_cap() {
        let mut cap = ByteCap::new(10);
        assert!(cap.declare(11).is_err());
        assert!(cap.declare(10).is_ok());
        cap.push(&[0; 6]).unwrap();
        assert!(cap.push(&[0; 5]).is_err());
        cap.push(&[0; 4]).unwrap();
        assert_eq!(cap.into_inner().len(), 10);
    }
}

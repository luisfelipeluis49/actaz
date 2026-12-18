use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use super::zapsign::ZapSignSigner;
use crate::config::services::Signatures as SignaturesConfig;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// One signer as the provider needs it. Plaintext leaves ActaZ only here, and only for the signers of the request.
pub struct OutboundSigner<'a> {
    pub name: &'a str,
    pub email: &'a str,
}

/// The exact bytes whose SHA-256 the member confirmed. `external_ref` carries no personal data.
pub struct OutboundDocument<'a> {
    pub pdf: &'a [u8],
    pub external_ref: &'a str,
    pub signers: &'a [OutboundSigner<'a>],
    pub callback_url: &'a str,
}

/// What the provider reports for one document.
#[derive(Clone, Debug)]
pub enum ProviderState {
    Pending,
    Refused,
    Signed(Vec<u8>),
}

/// Provider abstraction. Dyn-compatible on purpose: handlers hold `Arc<dyn Signer>`.
pub trait Signer: Send + Sync {
    fn provider(&self) -> &'static str;
    /// Sends the PDF and returns the provider's reference for it.
    fn send<'a>(&'a self, document: OutboundDocument<'a>) -> BoxFuture<'a, laravel::Result<String>>;
    fn fetch<'a>(&'a self, provider_ref: &'a str) -> BoxFuture<'a, laravel::Result<ProviderState>>;
}

/// Container-bound override for tests (`FakeSigner`). Without it the configured ZapSign adapter is used, or nothing
/// when no token is set, in which case the page says "assinatura não configurada".
#[derive(Clone, Default)]
pub struct SignerOverride(pub Option<Arc<dyn Signer>>);

/// Picks the signer for this request. `None` means the feature is disabled.
pub fn resolve_signer(over: &SignerOverride, config: &SignaturesConfig) -> laravel::Result<Option<Arc<dyn Signer>>> {
    if let Some(signer) = over.0.clone() {
        return Ok(Some(signer));
    }
    if !config.is_configured() {
        return Ok(None);
    }
    let token = config.zapsign_api_token.as_deref().unwrap_or_default();
    let signer = ZapSignSigner::new(&config.zapsign_base_url, token)?;
    Ok(Some(Arc::new(signer)))
}

//! The only place a production [`GeminiProvider`] is built, and it is always wrapped (ADR 0075).
//! `tests/llm_redaction_guard.rs` fails the build if `GeminiProvider` is constructed anywhere else.

use std::sync::Arc;

use laravel::config::app::Environment;

use super::provider::RedactingProvider;
use crate::config::services::Gemini;
use crate::services::agents::LlmProvider;
use crate::services::agents::gemini::{
    GeminiProvider, GeminiTransport, NoNetworkGeminiTransport, ReqwestGeminiTransport,
};

/// Wraps any provider (also the `RuntimeLlmOverride` test fakes) so it sees only redacted text.
pub fn wrap(inner: Arc<dyn LlmProvider>) -> Arc<dyn LlmProvider> {
    Arc::new(RedactingProvider::new(inner))
}

/// A test override (wrapped) when one is injected, otherwise the configured Gemini provider (wrapped).
pub fn resolve(
    override_provider: Option<&Arc<dyn LlmProvider>>,
    config: &Gemini,
    transport: Arc<dyn GeminiTransport>,
) -> Option<Arc<dyn LlmProvider>> {
    match override_provider {
        Some(custom) => Some(wrap(Arc::clone(custom))),
        None => gemini(config, transport),
    }
}

/// Gemini from config and an injected transport, wrapped. `None` when no API key is set.
pub fn gemini(config: &Gemini, transport: Arc<dyn GeminiTransport>) -> Option<Arc<dyn LlmProvider>> {
    let api_key = config.api_key.as_deref().map(str::trim).filter(|key| !key.is_empty())?;
    let provider = GeminiProvider::with_transport(
        api_key,
        [config.fast_model(), config.balanced_model(), config.reasoning_model()],
        config.fallback_models(),
        config.embedding_model(),
        transport,
    );
    Some(wrap(Arc::new(provider)))
}

/// Gemini from the environment config with the environment-appropriate transport, plus the embedding model name.
pub fn gemini_from_env() -> Option<(Arc<dyn LlmProvider>, String)> {
    let config = laravel::config();
    let section = config.section::<Gemini>();
    if !section.is_configured() {
        return None;
    }
    let transport: Arc<dyn GeminiTransport> = if config.app.env == Environment::Testing {
        Arc::new(NoNetworkGeminiTransport)
    } else {
        Arc::new(ReqwestGeminiTransport)
    };
    Some((gemini(section, transport)?, section.embedding_model()))
}

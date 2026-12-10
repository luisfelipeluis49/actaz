//! [`RedactingProvider`]: wraps any [`LlmProvider`] so only redacted text leaves the process.

use std::sync::Arc;

use super::map::{PlaceholderMap, redact};
use super::request::{redact_request, restore_completion};
use crate::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider,
};

pub struct RedactingProvider<P: LlmProvider + ?Sized> {
    inner: Arc<P>,
}

impl<P: LlmProvider + ?Sized> RedactingProvider<P> {
    pub fn new(inner: Arc<P>) -> Self {
        Self { inner }
    }
}

impl<P: LlmProvider + ?Sized> LlmProvider for RedactingProvider<P> {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        Box::pin(async move {
            let mut map = PlaceholderMap::new();
            let redacted = redact_request(request, &mut map);
            let mut completion = self.inner.complete(&redacted).await?;
            let json_mode = request.options.response_mime_type.as_deref() == Some("application/json");
            restore_completion(&mut completion, &map, json_mode);
            Ok(completion)
        })
    }

    /// One-way: the vector is computed from redacted text and nothing is restored (indexed chunks and queries alike).
    fn embed<'a>(&'a self, request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async move {
            let mut map = PlaceholderMap::new();
            let redacted = EmbeddingRequest {
                text: redact(&request.text, &mut map),
                ..request.clone()
            };
            self.inner.embed(&redacted).await
        })
    }
}

pub mod gemini;

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentMessage {
    pub role: MessageRole,
    pub content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<ContentPart>,
}

impl AgentMessage {
    pub fn text(role: MessageRole, content: impl Into<String>) -> Self {
        Self {
            role,
            content: content.into(),
            parts: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageRole {
    System,
    User,
    Assistant,
}

/// Extensible multimodal content parts. The current text adapter sends `Text`; other variants
/// let future provider adapters add images, audio, and documents without changing the trait.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentPart {
    Text { text: String },
    Image { mime_type: String, data: String },
    File { uri: String, mime_type: Option<String> },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProviderContinuation {
    /// Provider and model bind a continuation to the implementation that produced it.
    pub provider: String,
    pub model: String,
    /// Provider-owned opaque turns, including thought signatures. Do not inspect or rewrite them.
    pub opaque: Vec<serde_json::Value>,
}

/// Turns preserve model-generated function-call steps and their opaque continuation data.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AgentTurn {
    Message(AgentMessage),
    AssistantToolCalls {
        content: String,
        calls: Vec<ToolCall>,
        continuation: ProviderContinuation,
    },
    ToolResult {
        call_id: String,
        name: String,
        result: serde_json::Value,
    },
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CompletionOptions {
    pub max_output_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub thinking_level: Option<String>,
    /// Provider-specific structured output mode, e.g. `application/json` plus a JSON schema.
    pub response_mime_type: Option<String>,
    pub response_schema: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CompletionRequest {
    pub tier: ModelTier,
    pub turns: Vec<AgentTurn>,
    #[serde(default)]
    pub tools: Vec<ToolDefinition>,
    #[serde(default)]
    pub options: CompletionOptions,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TokenUsage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub thought_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentCompletion {
    pub content: String,
    pub provider: String,
    pub model: String,
    pub tool_calls: Vec<ToolCall>,
    pub citations: Vec<String>,
    pub finish_reason: Option<String>,
    pub usage: Option<TokenUsage>,
    pub request_id: Option<String>,
    pub continuation: Option<ProviderContinuation>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelTier {
    Fast,
    Balanced,
    Reasoning,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LlmError {
    #[error("LLM provider is not configured")]
    NotConfigured,
    #[error("LLM provider authentication failed")]
    Authentication,
    #[error("LLM provider rate limit reached (retry after {retry_after_secs:?} seconds)")]
    RateLimited { retry_after_secs: Option<u64> },
    #[error("LLM provider request timed out")]
    Timeout,
    #[error("LLM model is not available")]
    ModelUnavailable,
    #[error("LLM provider billing is unavailable")]
    BillingRequired,
    #[error("LLM provider quota is exhausted (retry after {retry_after_secs:?} seconds)")]
    QuotaExhausted { retry_after_secs: Option<u64> },
    #[error("LLM provider rejected the request")]
    RequestInvalid,
    #[error("LLM provider does not support this content type")]
    UnsupportedContentType,
    #[error("LLM provider returned invalid tool calls")]
    InvalidToolCalls,
    #[error("LLM provider returned an invalid response")]
    InvalidResponse,
    #[error("LLM provider transport failed")]
    Transport,
    #[error("LLM continuation does not match this provider and model")]
    ContinuationMismatch,
    #[error("LLM provider returned an invalid embedding")]
    InvalidEmbedding,
    #[error("LLM request time budget expired")]
    CallBudgetExceeded,
}

impl LlmError {
    pub(crate) fn may_fallback(&self) -> bool {
        matches!(
            self,
            Self::ModelUnavailable | Self::RateLimited { .. } | Self::Timeout | Self::Transport | Self::InvalidResponse
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbeddingPurpose {
    Query,
    Document,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EmbeddingRequest {
    pub text: String,
    pub purpose: EmbeddingPurpose,
    pub output_dimensions: u16,
}

impl EmbeddingRequest {
    pub fn query(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            purpose: EmbeddingPurpose::Query,
            output_dimensions: DEFAULT_EMBEDDING_DIMENSIONS,
        }
    }

    pub fn document(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            purpose: EmbeddingPurpose::Document,
            output_dimensions: DEFAULT_EMBEDDING_DIMENSIONS,
        }
    }
}

pub const DEFAULT_EMBEDDING_DIMENSIONS: u16 = 1536;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Embedding {
    pub model: String,
    pub values: Vec<f32>,
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Provider-agnostic LLM abstraction (see ADR 0006).
pub trait LlmProvider: Send + Sync {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>>;

    fn embed<'a>(&'a self, request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>>;
}

/// Deterministic fake LLM provider for tests and offline development.
#[derive(Clone, Default)]
pub struct FakeLlmProvider;

impl LlmProvider for FakeLlmProvider {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        let last = request
            .turns
            .iter()
            .rev()
            .find_map(|turn| match turn {
                AgentTurn::Message(message) if message.role == MessageRole::User => Some(message.content.clone()),
                AgentTurn::ToolResult { result, .. } => Some(result.to_string()),
                _ => None,
            })
            .unwrap_or_default();
        let model = match request.tier {
            ModelTier::Fast => "fake-fast-v1",
            ModelTier::Balanced => "fake-balanced-v1",
            ModelTier::Reasoning => "fake-reasoning-v1",
        };
        Box::pin(async move {
            Ok(AgentCompletion {
                content: format!("[fake:{model}] {last}"),
                provider: "fake".into(),
                model: model.to_string(),
                tool_calls: Vec::new(),
                citations: Vec::new(),
                finish_reason: Some("completed".into()),
                usage: None,
                request_id: None,
                continuation: None,
            })
        })
    }

    fn embed<'a>(&'a self, request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        let len = request.text.len() as f32;
        let dimensions = request.output_dimensions as usize;
        Box::pin(async move {
            if dimensions == 0 {
                return Err(LlmError::InvalidEmbedding);
            }
            let mut values = vec![0.0; dimensions];
            values[0] = len;
            if dimensions > 1 {
                values[1] = 1.0;
            }
            Ok(Embedding {
                model: "fake-embedding-v1".into(),
                values,
            })
        })
    }
}

/// A common wall-clock budget covers every configured chat-model fallback attempt.
pub(crate) const PROVIDER_CALL_BUDGET: Duration = Duration::from_secs(25);

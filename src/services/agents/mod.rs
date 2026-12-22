pub mod gemini;

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::services::publications::rate_limiter::Clock;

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

/// Extensible multimodal content parts.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentPart {
    Text { text: String },
    Image { mime_type: String, data: String },
    Document { mime_type: String, data: String },
    Audio { mime_type: String, data: String },
    Video { mime_type: String, data: String },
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
    /// The most the model may write, its thoughts included: a limit they use up brings back a cut or empty answer.
    pub max_output_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub thinking_level: Option<String>,
    /// Provider-specific structured output mode, e.g. `application/json` plus a JSON schema.
    pub response_mime_type: Option<String>,
    pub response_schema: Option<serde_json::Value>,
    /// What the request may take, all attempts and models together; 25 s when unset (ADR 0046).
    pub budget: Option<Duration>,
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

impl AgentCompletion {
    /// Whether the model stopped at its output limit, so that the text or the tool calls may miss their end.
    pub fn is_cut(&self) -> bool {
        self.finish_reason.as_deref() == Some(CUT_STATUS)
    }

    /// The completion for a caller that cannot use a cut one.
    pub fn whole(self) -> Result<Self, LlmError> {
        if self.is_cut() {
            Err(LlmError::Incomplete)
        } else {
            Ok(self)
        }
    }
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
    #[error("LLM provider stopped at the output limit before a usable answer")]
    Incomplete,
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
            Self::ModelUnavailable
                | Self::RateLimited { .. }
                | Self::Timeout
                | Self::Transport
                | Self::InvalidResponse
                | Self::Incomplete
        )
    }

    /// The word stored with a failed call (`agent_messages.finish_reason`): the kind of error, never the provider's
    /// message.
    pub fn word(&self) -> &'static str {
        match self {
            Self::Transport => "unavailable",
            Self::Timeout | Self::CallBudgetExceeded => "timeout",
            Self::RateLimited { .. } => "rate_limited",
            Self::QuotaExhausted { .. } => "quota",
            Self::NotConfigured | Self::Authentication | Self::BillingRequired => "account",
            Self::ModelUnavailable => "model_unavailable",
            Self::RequestInvalid | Self::UnsupportedContentType | Self::ContinuationMismatch => "refused",
            Self::InvalidToolCalls | Self::InvalidResponse | Self::InvalidEmbedding => "invalid_response",
            Self::Incomplete => CUT_STATUS,
        }
    }

    /// The error code of a run that ended with this error. It decides what the person is told: try again in a few
    /// minutes, tell the administrator, or neither.
    pub fn run_error_code(&self) -> &'static str {
        match self {
            Self::Transport | Self::Timeout | Self::RateLimited { .. } => "provider_unavailable",
            Self::NotConfigured | Self::Authentication | Self::BillingRequired | Self::QuotaExhausted { .. } => {
                "provider_account"
            }
            Self::CallBudgetExceeded => "time_budget_exceeded",
            _ => "provider_error",
        }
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

/// The status of an interaction that stopped at its output limit.
const CUT_STATUS: &str = "incomplete";

/// What a request may take by default, all attempts and models together: somebody waits for the page (ADR 0046).
pub(crate) const PROVIDER_CALL_BUDGET: Duration = Duration::from_secs(25);
/// The same for a request from a job of two minutes: nobody waits for a page.
pub(crate) const JOB_CALL_BUDGET: Duration = Duration::from_secs(60);

/// How often one model is asked when the error may pass by itself.
const ATTEMPTS_PER_MODEL: u32 = 3;
/// A longer `Retry-After` is not worth the wait.
const LONGEST_RETRY_AFTER: Duration = Duration::from_secs(10);

/// Plans the attempts of one request: which model is asked next, for how long, and when to give up (ADR 0046).
pub(crate) struct Attempts<'a> {
    clock: &'a dyn Clock,
    models: Vec<String>,
    current: usize,
    /// Attempts the current model already failed.
    failed: u32,
    ends_at: Duration,
    /// The longest one attempt may take while others can still follow: 40 % of the budget.
    share: Duration,
    /// The other 60 %, all that is left once an attempt hung.
    rest: Duration,
}

impl<'a> Attempts<'a> {
    /// `models` in the order they are asked, at least one.
    pub(crate) fn new(clock: &'a dyn Clock, models: Vec<String>, budget: Duration) -> Self {
        let share = budget * 2 / 5;
        Self {
            clock,
            models,
            current: 0,
            failed: 0,
            ends_at: clock.now() + budget,
            share,
            rest: budget - share,
        }
    }

    pub(crate) fn model(&self) -> &str {
        &self.models[self.current]
    }

    /// How long the next attempt may take: its share while others can still follow, then all the time left.
    pub(crate) fn time(&self) -> Duration {
        let left = self.left();
        let may_retry = self.failed + 1 < ATTEMPTS_PER_MODEL && left > self.rest;
        if self.has_next_model() || may_retry {
            self.share.min(left)
        } else {
            left
        }
    }

    /// Prepares the attempt that follows `error`, after a pause when the same model is asked again. Gives the error
    /// back when none can follow: it does not pass by itself, or the attempts, the models or the time ran out.
    pub(crate) async fn after(&mut self, error: LlmError) -> Result<(), LlmError> {
        self.failed += 1;
        if let Some(pause) = self.pause_before_retry(&error) {
            self.clock.sleep(pause).await;
            return Ok(());
        }
        if error.may_fallback() && self.has_next_model() && !self.left().is_zero() {
            self.current += 1;
            self.failed = 0;
            return Ok(());
        }
        Err(error)
    }

    /// The pause before the same model is asked again. `None` when it should not be: the error does not pass by itself,
    /// or the attempts or the time ran out. A model that hung is not asked again while another one can answer.
    fn pause_before_retry(&self, error: &LlmError) -> Option<Duration> {
        let asked = match error {
            LlmError::Transport | LlmError::Timeout => Duration::ZERO,
            LlmError::RateLimited { retry_after_secs } => Duration::from_secs(retry_after_secs.unwrap_or_default()),
            _ => return None,
        };
        if self.failed >= ATTEMPTS_PER_MODEL || asked > LONGEST_RETRY_AFTER {
            return None;
        }
        let pause = with_jitter(asked.max(backoff(self.failed)));
        let needed = if self.has_next_model() {
            self.rest
        } else {
            self.share / 2
        };
        (self.left() >= pause + needed).then_some(pause)
    }

    fn has_next_model(&self) -> bool {
        self.current + 1 < self.models.len()
    }

    fn left(&self) -> Duration {
        self.ends_at.saturating_sub(self.clock.now())
    }
}

/// 1 s after the first failure of a model, then twice as long each time.
fn backoff(failed: u32) -> Duration {
    Duration::from_secs(1 << failed.saturating_sub(1))
}

/// Up to a quarter more, so that requests that failed together do not come back together.
fn with_jitter(pause: Duration) -> Duration {
    let random = (uuid::Uuid::new_v4().as_u128() % 1_000) as u32;
    pause + pause * random / 4_000
}

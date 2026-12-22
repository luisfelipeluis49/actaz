//! Gemini Developer API adapter using the Interactions API for chat and function calling.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use laravel::http::client::reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue, RETRY_AFTER};
use laravel::http::client::reqwest::redirect::Policy;
use serde_json::{Value, json};

use super::{
    AgentCompletion, AgentTurn, Attempts, CompletionRequest, ContentPart, Embedding, EmbeddingPurpose,
    EmbeddingRequest, LlmError, LlmProvider, MessageRole, ModelTier, ProviderContinuation, TokenUsage, ToolCall,
};
use crate::services::publications::rate_limiter::{Clock, FakeClock, SystemClock};

pub const INTERACTIONS_URL: &str = "https://generativelanguage.googleapis.com/v1beta/interactions";
pub const DEFAULT_EMBEDDING_MODEL: &str = "gemini-embedding-001";
pub const DEFAULT_EMBEDDING_DIMENSIONS: u16 = super::DEFAULT_EMBEDDING_DIMENSIONS;
pub const EMBEDDING_URL: &str = "https://generativelanguage.googleapis.com/v1beta/models";
pub const DEFAULT_FAST_MODEL: &str = "gemini-3.5-flash-lite";
pub const DEFAULT_BALANCED_MODEL: &str = "gemini-3.8-flash";
pub const DEFAULT_REASONING_MODEL: &str = "gemini-3.8-flash";
/// Interactions API inline base64 payload budget (20 MiB; see ADR 0052).
pub const MAX_INLINE_DATA_BYTES: usize = 20 * 1024 * 1024;

pub type GeminiTransportFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ProviderHttpResponse, TransportError>> + Send + 'a>>;

/// A redacted request sent to the provider. The API key's `HeaderValue` is marked sensitive before
/// insertion, so its `Debug` representation is redacted by `http::HeaderValue` itself.
#[derive(Clone)]
pub struct ProviderHttpRequest {
    pub url: String,
    pub headers: HeaderMap,
    pub body: Value,
    pub timeout: Duration,
}

impl fmt::Debug for ProviderHttpRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProviderHttpRequest")
            .field("url", &self.url)
            .field("headers", &self.headers)
            .field("body", &"[redacted]")
            .field("timeout", &self.timeout)
            .finish()
    }
}

#[derive(Clone, Debug)]
pub struct ProviderHttpResponse {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportError {
    Timeout,
    Network,
}

/// Narrow transport seam keeps provider tests offline and makes request redaction observable.
pub trait GeminiTransport: Send + Sync {
    fn send<'a>(&'a self, request: ProviderHttpRequest) -> GeminiTransportFuture<'a>;

    /// The clock of the attempts and the pauses between them. A transport without a network returns a fake one, so
    /// that nobody waits.
    fn clock(&self) -> Arc<dyn Clock> {
        Arc::new(SystemClock::default())
    }
}

#[derive(Clone, Default)]
pub(crate) struct ReqwestGeminiTransport;

impl GeminiTransport for ReqwestGeminiTransport {
    fn send<'a>(&'a self, request: ProviderHttpRequest) -> GeminiTransportFuture<'a> {
        Box::pin(async move {
            let client = laravel::http::client::reqwest::Client::builder()
                .redirect(Policy::none())
                .timeout(request.timeout)
                .build()
                .map_err(|_| TransportError::Network)?;
            let response = client
                .post(&request.url)
                .headers(request.headers)
                .json(&request.body)
                .send()
                .await
                .map_err(|error| {
                    if error.is_timeout() {
                        TransportError::Timeout
                    } else {
                        TransportError::Network
                    }
                })?;
            let status = response.status().as_u16();
            let headers = response.headers().clone();
            let body = response.bytes().await.map_err(|error| {
                if error.is_timeout() {
                    TransportError::Timeout
                } else {
                    TransportError::Network
                }
            })?;
            Ok(ProviderHttpResponse {
                status,
                headers,
                body: body.to_vec(),
            })
        })
    }
}

/// Refuses every live provider call in tests that did not install an explicit fake: it fails like an
/// offline network. It returns an error rather than panicking, so the outcome does not depend on a
/// `catch_unwind` (Cranelift dev builds abort on panic). It never logs: this module must not log.
#[derive(Clone, Default)]
pub(crate) struct NoNetworkGeminiTransport;

impl GeminiTransport for NoNetworkGeminiTransport {
    fn send<'a>(&'a self, _request: ProviderHttpRequest) -> GeminiTransportFuture<'a> {
        Box::pin(async { Err(TransportError::Network) })
    }

    fn clock(&self) -> Arc<dyn Clock> {
        Arc::new(FakeClock::default())
    }
}

#[derive(Clone)]
pub struct GeminiProvider {
    api_key: String,
    tier_models: [String; 3],
    fallback_models: Vec<String>,
    embedding_model: String,
    clock: Arc<dyn Clock>,
    transport: Arc<dyn GeminiTransport>,
}

impl GeminiProvider {
    /// A transport must always be supplied explicitly; the live HTTP transport is only bound by
    /// application configuration and test apps replace it with a fail-closed fake.
    pub fn with_transport(
        api_key: impl Into<String>,
        tier_models: [String; 3],
        fallback_models: Vec<String>,
        embedding_model: impl Into<String>,
        transport: Arc<dyn GeminiTransport>,
    ) -> Self {
        Self {
            api_key: api_key.into(),
            tier_models,
            fallback_models,
            embedding_model: embedding_model.into(),
            clock: transport.clock(),
            transport,
        }
    }

    fn model_for_tier(&self, tier: ModelTier) -> &str {
        match tier {
            ModelTier::Fast => &self.tier_models[0],
            ModelTier::Balanced => &self.tier_models[1],
            ModelTier::Reasoning => &self.tier_models[2],
        }
    }

    fn model_candidates(&self, tier: ModelTier) -> Vec<String> {
        let primary = self.model_for_tier(tier).trim().to_string();
        let mut models = vec![primary.clone()];
        for model in &self.fallback_models {
            let model = model.trim();
            if !model.is_empty() && !models.iter().any(|candidate| candidate == model) {
                models.push(model.to_string());
            }
        }
        models
    }

    fn request(&self, url: String, body: Value, timeout: Duration) -> Result<ProviderHttpRequest, LlmError> {
        if self.api_key.trim().is_empty() {
            return Err(LlmError::NotConfigured);
        }
        let mut key = HeaderValue::from_str(&self.api_key).map_err(|_| LlmError::RequestInvalid)?;
        key.set_sensitive(true);
        let mut headers = HeaderMap::new();
        headers.insert(HeaderName::from_static("x-goog-api-key"), key);
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        Ok(ProviderHttpRequest {
            url,
            headers,
            body,
            timeout,
        })
    }

    /// One attempt, within the request's own timeout.
    async fn send(&self, request: ProviderHttpRequest) -> Result<ProviderHttpResponse, LlmError> {
        let time = request.timeout;
        if time.is_zero() {
            return Err(LlmError::CallBudgetExceeded);
        }
        match tokio::time::timeout(time, self.transport.send(request)).await {
            Ok(Ok(response)) => Ok(response),
            Ok(Err(TransportError::Timeout)) | Err(_) => Err(LlmError::Timeout),
            Ok(Err(TransportError::Network)) => Err(LlmError::Transport),
        }
    }

    async fn interaction(
        &self,
        model: &str,
        request: &CompletionRequest,
        time: Duration,
    ) -> Result<AgentCompletion, LlmError> {
        let (input, system_instruction) = interaction_input(&request.turns)?;
        let thinking_level = request.options.thinking_level.as_deref().unwrap_or(match request.tier {
            ModelTier::Fast => "low",
            ModelTier::Balanced => "medium",
            ModelTier::Reasoning => "high",
        });
        let mut body = json!({
            "model": model,
            "store": false,
            "input": input,
            "generation_config": {
                "thinking_level": thinking_level,
                "max_output_tokens": request.options.max_output_tokens.unwrap_or(1024),
            },
        });
        if let Some(system_instruction) = system_instruction {
            body["system_instruction"] = json!(system_instruction);
        }
        if let Some(temperature) = request.options.temperature {
            body["generation_config"]["temperature"] = shortest_f32_json(temperature);
        }
        if let Some(mime_type) = request.options.response_mime_type.as_deref() {
            let mut response_format = json!({ "type": "text", "mime_type": mime_type });
            if let Some(schema) = request.options.response_schema.as_ref() {
                response_format["schema"] = schema.clone();
            }
            body["response_format"] = response_format;
        }
        if !request.tools.is_empty() {
            body["tools"] = Value::Array(
                request
                    .tools
                    .iter()
                    .map(|tool| {
                        json!({
                            "type": "function",
                            "name": tool.name,
                            "description": tool.description,
                            "parameters": tool.parameters,
                        })
                    })
                    .collect(),
            );
        }

        let request = self.request(INTERACTIONS_URL.to_string(), body, time)?;
        let response = self.send(request).await?;
        if !(200..300).contains(&response.status) {
            return Err(classify_provider_error(&response));
        }
        let response_id = response
            .headers
            .get("x-request-id")
            .and_then(|header| header.to_str().ok())
            .map(str::to_owned);
        let payload: Value = serde_json::from_slice(&response.body).map_err(|_| LlmError::InvalidResponse)?;
        let cut = payload.get("status").and_then(Value::as_str) == Some(super::CUT_STATUS);
        parse_completion(payload, response_id, model).map_err(|error| if cut { LlmError::Incomplete } else { error })
    }

    async fn complete_models(&self, request: &CompletionRequest) -> Result<AgentCompletion, LlmError> {
        if self.api_key.trim().is_empty() {
            return Err(LlmError::NotConfigured);
        }
        let pinned_model = continuation_model(&request.turns)?;
        let models = match pinned_model {
            Some(model) => vec![model],
            None => self.model_candidates(request.tier),
        };
        let budget = request.options.budget.unwrap_or(super::PROVIDER_CALL_BUDGET);
        let mut attempts = Attempts::new(self.clock.as_ref(), models, budget);
        loop {
            match self.interaction(attempts.model(), request, attempts.time()).await {
                Ok(completion) => {
                    validate_tool_call_batch(&completion.tool_calls, &request.tools)?;
                    return Ok(completion);
                }
                Err(error) => attempts.after(error).await?,
            }
        }
    }

    /// Embeddings get the attempts but no other model: its vectors would not be comparable.
    async fn embed_with_attempts(&self, request: &EmbeddingRequest) -> Result<Embedding, LlmError> {
        let models = vec![self.embedding_model.clone()];
        let mut attempts = Attempts::new(self.clock.as_ref(), models, super::PROVIDER_CALL_BUDGET);
        loop {
            match self.embed_request(request, attempts.time()).await {
                Ok(embedding) => return Ok(embedding),
                Err(error) => attempts.after(error).await?,
            }
        }
    }

    async fn embed_request(&self, request: &EmbeddingRequest, time: Duration) -> Result<Embedding, LlmError> {
        if self.api_key.trim().is_empty() {
            return Err(LlmError::NotConfigured);
        }
        if request.output_dimensions == 0 || request.output_dimensions > 2000 {
            return Err(LlmError::RequestInvalid);
        }
        let task_type = match request.purpose {
            EmbeddingPurpose::Query => "RETRIEVAL_QUERY",
            EmbeddingPurpose::Document => "RETRIEVAL_DOCUMENT",
        };
        let url = format!("{EMBEDDING_URL}/{}:embedContent", self.embedding_model);
        let body = json!({
            "model": format!("models/{}", self.embedding_model),
            "content": { "parts": [{ "text": request.text }] },
            "taskType": task_type,
            "outputDimensionality": request.output_dimensions,
        });
        let http_request = self.request(url, body, time)?;
        let response = self.send(http_request).await?;
        if !(200..300).contains(&response.status) {
            return Err(classify_provider_error(&response));
        }
        let payload: Value = serde_json::from_slice(&response.body).map_err(|_| LlmError::InvalidResponse)?;
        let values = payload
            .get("embedding")
            .and_then(|embedding| embedding.get("values"))
            .and_then(Value::as_array)
            .ok_or(LlmError::InvalidResponse)?
            .iter()
            .map(|value| {
                value
                    .as_f64()
                    .filter(|number| number.is_finite())
                    .map(|number| number as f32)
                    .filter(|number| number.is_finite())
                    .ok_or(LlmError::InvalidResponse)
            })
            .collect::<Result<Vec<_>, _>>()?;
        if values.len() != request.output_dimensions as usize {
            return Err(LlmError::InvalidResponse);
        }
        Ok(Embedding {
            model: self.embedding_model.clone(),
            values,
        })
    }
}

impl LlmProvider for GeminiProvider {
    fn complete<'a>(
        &'a self,
        request: &'a CompletionRequest,
    ) -> super::BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        Box::pin(async move { self.complete_models(request).await })
    }

    fn embed<'a>(&'a self, request: &'a EmbeddingRequest) -> super::BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async move { self.embed_with_attempts(request).await })
    }
}

fn interaction_input(turns: &[AgentTurn]) -> Result<(Vec<Value>, Option<String>), LlmError> {
    let mut input = Vec::new();
    let mut system_instruction = Vec::new();
    let mut calls = HashMap::<String, String>::new();
    let mut results = HashSet::new();
    for turn in turns {
        match turn {
            AgentTurn::Message(message) if message.role == MessageRole::System => {
                system_instruction.push(message.content.clone());
            }
            AgentTurn::Message(message) => {
                input.push(json!({
                    "type": match message.role { MessageRole::User => "user_input", MessageRole::Assistant => "model_output", MessageRole::System => unreachable!() },
                    "content": message_content(message)?,
                }));
            }
            AgentTurn::AssistantToolCalls {
                calls: tool_calls,
                continuation,
                ..
            } => {
                if continuation.provider != "gemini" || continuation.model.trim().is_empty() || tool_calls.is_empty() {
                    return Err(LlmError::ContinuationMismatch);
                }
                let raw_calls = continuation
                    .opaque
                    .iter()
                    .filter(|step| step.get("type").and_then(Value::as_str) == Some("function_call"))
                    .filter_map(|step| {
                        Some((
                            step.get("id")?.as_str()?.to_string(),
                            step.get("name")?.as_str()?.to_string(),
                        ))
                    })
                    .collect::<HashMap<_, _>>();
                if raw_calls.len() != tool_calls.len()
                    || tool_calls
                        .iter()
                        .any(|call| raw_calls.get(&call.id) != Some(&call.name))
                {
                    return Err(LlmError::InvalidResponse);
                }
                for call in tool_calls {
                    if calls.insert(call.id.clone(), call.name.clone()).is_some() {
                        return Err(LlmError::InvalidResponse);
                    }
                }
                // Append the provider-owned steps exactly as received so thought signatures survive.
                input.extend(continuation.opaque.iter().cloned());
            }
            AgentTurn::ToolResult { call_id, name, result } => {
                if calls.get(call_id).map(String::as_str) != Some(name.as_str()) || !results.insert(call_id.clone()) {
                    return Err(LlmError::InvalidResponse);
                }
                input.push(json!({
                    "type": "function_result",
                    "name": name,
                    "call_id": call_id,
                    "result": [{ "type": "text", "text": result.to_string() }],
                }));
            }
        }
    }
    if calls.keys().any(|call_id| !results.contains(call_id)) {
        return Err(LlmError::InvalidResponse);
    }
    if input.is_empty() {
        return Err(LlmError::RequestInvalid);
    }
    let system_instruction = (!system_instruction.is_empty()).then(|| system_instruction.join("\n\n"));
    Ok((input, system_instruction))
}

fn message_content(message: &super::AgentMessage) -> Result<Value, LlmError> {
    let mut inline_bytes = 0_usize;
    let parts = if message.parts.is_empty() {
        vec![json!({ "type": "text", "text": message.content })]
    } else {
        message
            .parts
            .iter()
            .map(|part| match part {
                ContentPart::Text { text } => Ok(json!({ "type": "text", "text": text })),
                ContentPart::Image { mime_type, data } => {
                    let mime_type = mime_type.trim().to_ascii_lowercase();
                    if !supported_image_mime(&mime_type) {
                        return Err(LlmError::UnsupportedContentType);
                    }
                    inline_bytes = inline_bytes.saturating_add(data.len());
                    if inline_bytes > MAX_INLINE_DATA_BYTES {
                        return Err(LlmError::RequestInvalid);
                    }
                    Ok(json!({ "type": "image", "mime_type": mime_type, "data": data }))
                }
                ContentPart::Document { mime_type, data } => {
                    let mime_type = mime_type.trim().to_ascii_lowercase();
                    if mime_type != "application/pdf" {
                        return Err(LlmError::UnsupportedContentType);
                    }
                    inline_bytes = inline_bytes.saturating_add(data.len());
                    if inline_bytes > MAX_INLINE_DATA_BYTES {
                        return Err(LlmError::RequestInvalid);
                    }
                    Ok(json!({ "type": "document", "mime_type": mime_type, "data": data }))
                }
                ContentPart::Audio { mime_type, data } => {
                    let mime_type = mime_type.trim().to_ascii_lowercase();
                    if !supported_audio_mime(&mime_type) {
                        return Err(LlmError::UnsupportedContentType);
                    }
                    inline_bytes = inline_bytes.saturating_add(data.len());
                    if inline_bytes > MAX_INLINE_DATA_BYTES {
                        return Err(LlmError::RequestInvalid);
                    }
                    Ok(json!({ "type": "audio", "mime_type": mime_type, "data": data }))
                }
                ContentPart::Video { mime_type, data } => {
                    let mime_type = mime_type.trim().to_ascii_lowercase();
                    if !supported_video_mime(&mime_type) {
                        return Err(LlmError::UnsupportedContentType);
                    }
                    inline_bytes = inline_bytes.saturating_add(data.len());
                    if inline_bytes > MAX_INLINE_DATA_BYTES {
                        return Err(LlmError::RequestInvalid);
                    }
                    Ok(json!({ "type": "video", "mime_type": mime_type, "data": data }))
                }
                ContentPart::File {
                    uri,
                    mime_type: Some(mime_type),
                } => {
                    let mime_type = mime_type.trim().to_ascii_lowercase();
                    let kind = match content_kind(&mime_type) {
                        Some(kind) => kind,
                        None => return Err(LlmError::UnsupportedContentType),
                    };
                    Ok(json!({ "type": kind, "uri": uri, "mime_type": mime_type }))
                }
                ContentPart::File { mime_type: None, .. } => Err(LlmError::UnsupportedContentType),
            })
            .collect::<Result<Vec<_>, _>>()?
    };
    Ok(Value::Array(parts))
}

pub fn is_supported_mime(mime_type: &str) -> bool {
    content_kind(mime_type).is_some()
}

fn content_kind(mime_type: &str) -> Option<&'static str> {
    let mime_type = mime_type.trim().to_ascii_lowercase();
    if mime_type == "application/pdf" {
        Some("document")
    } else if supported_image_mime(&mime_type) {
        Some("image")
    } else if supported_audio_mime(&mime_type) {
        Some("audio")
    } else if supported_video_mime(&mime_type) {
        Some("video")
    } else {
        None
    }
}

fn supported_image_mime(mime_type: &str) -> bool {
    matches!(
        mime_type.trim().to_ascii_lowercase().as_str(),
        "image/png" | "image/jpeg" | "image/webp" | "image/heic" | "image/heif"
    )
}

fn supported_audio_mime(mime_type: &str) -> bool {
    matches!(
        mime_type.trim().to_ascii_lowercase().as_str(),
        "audio/wav"
            | "audio/mp3"
            | "audio/aiff"
            | "audio/aac"
            | "audio/ogg"
            | "audio/flac"
            | "audio/mpeg"
            | "audio/m4a"
            | "audio/l16"
            | "audio/opus"
            | "audio/alaw"
            | "audio/mulaw"
            | "audio/webm"
    )
}

fn supported_video_mime(mime_type: &str) -> bool {
    matches!(
        mime_type.trim().to_ascii_lowercase().as_str(),
        "video/mp4"
            | "video/mpeg"
            | "video/mov"
            | "video/avi"
            | "video/x-flv"
            | "video/mpg"
            | "video/webm"
            | "video/wmv"
            | "video/3gpp"
    )
}

fn continuation_model(turns: &[AgentTurn]) -> Result<Option<String>, LlmError> {
    let mut pinned: Option<&str> = None;
    for turn in turns {
        if let AgentTurn::AssistantToolCalls { continuation, .. } = turn {
            if continuation.provider != "gemini" || continuation.model.trim().is_empty() {
                return Err(LlmError::ContinuationMismatch);
            }
            if pinned.is_some_and(|model| model != continuation.model) {
                return Err(LlmError::ContinuationMismatch);
            }
            pinned = Some(&continuation.model);
        }
    }
    Ok(pinned.map(str::to_owned))
}

fn parse_completion(
    payload: Value,
    header_request_id: Option<String>,
    requested_model: &str,
) -> Result<AgentCompletion, LlmError> {
    let steps = payload
        .get("steps")
        .and_then(Value::as_array)
        .ok_or(LlmError::InvalidResponse)?;
    let mut content = String::new();
    let mut tool_calls = Vec::new();
    for step in steps {
        match step.get("type").and_then(Value::as_str) {
            Some("model_output") => {
                if let Some(text) = step.get("content").and_then(Value::as_str) {
                    content.push_str(text);
                } else if let Some(parts) = step.get("content").and_then(Value::as_array) {
                    for part in parts {
                        if part.get("type").and_then(Value::as_str) == Some("text") {
                            if let Some(text) = part.get("text").and_then(Value::as_str) {
                                content.push_str(text);
                            } else {
                                return Err(LlmError::InvalidResponse);
                            }
                        }
                    }
                }
            }
            Some("function_call") => {
                let id = nonempty_string(step.get("id")).ok_or(LlmError::InvalidResponse)?;
                let name = nonempty_string(step.get("name")).ok_or(LlmError::InvalidResponse)?;
                let arguments = step.get("arguments").ok_or(LlmError::InvalidResponse)?;
                if !arguments.is_object() {
                    return Err(LlmError::InvalidResponse);
                }
                tool_calls.push(ToolCall {
                    id,
                    name,
                    arguments: arguments.clone(),
                });
            }
            _ => {}
        }
    }
    if content.trim().is_empty() && tool_calls.is_empty() {
        return Err(LlmError::InvalidResponse);
    }
    let actual_model = payload
        .get("model")
        .and_then(Value::as_str)
        .filter(|model| !model.is_empty())
        .unwrap_or(requested_model)
        .to_string();
    let continuation = (!tool_calls.is_empty()).then(|| ProviderContinuation {
        provider: "gemini".into(),
        model: actual_model.clone(),
        opaque: steps.clone(),
    });
    let usage = payload.get("usage").map(parse_usage);
    Ok(AgentCompletion {
        content: content.trim().to_string(),
        provider: "gemini".into(),
        model: actual_model,
        tool_calls,
        citations: Vec::new(),
        finish_reason: payload.get("status").and_then(Value::as_str).map(str::to_string),
        usage,
        request_id: payload
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or(header_request_id),
        continuation,
    })
}

fn validate_tool_call_batch(calls: &[ToolCall], definitions: &[super::ToolDefinition]) -> Result<(), LlmError> {
    let declared_names = definitions
        .iter()
        .map(|tool| tool.name.as_str())
        .collect::<HashSet<_>>();
    let mut call_ids = HashSet::new();
    if calls.iter().any(|call| {
        call.id.trim().is_empty() || !call_ids.insert(call.id.as_str()) || !declared_names.contains(call.name.as_str())
    }) {
        return Err(LlmError::InvalidToolCalls);
    }
    Ok(())
}

fn parse_usage(value: &Value) -> TokenUsage {
    let get = |names: &[&str]| names.iter().find_map(|name| value.get(*name).and_then(Value::as_u64));
    TokenUsage {
        input_tokens: get(&["total_input_tokens", "input_tokens", "prompt_token_count"]),
        output_tokens: get(&["total_output_tokens", "output_tokens", "candidates_token_count"]),
        thought_tokens: get(&["total_thought_tokens", "thought_tokens"]),
        total_tokens: get(&["total_tokens", "total_token_count"]),
    }
}

fn nonempty_string(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn classify_provider_error(response: &ProviderHttpResponse) -> LlmError {
    let payload = serde_json::from_slice::<Value>(&response.body).unwrap_or(Value::Null);
    let error = payload.get("error").unwrap_or(&Value::Null);
    let code = error
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let provider_status = error
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let retry_after_secs = response
        .headers
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse().ok())
        .or_else(|| retry_delay(error));

    // Gemini Interactions codes are allowlisted. Provider messages are deliberately ignored because
    // they can contain request content or other unsafe diagnostics.
    match (code.as_str(), provider_status.as_str()) {
        (_, "model_not_found") | ("model_not_found", _) => return LlmError::ModelUnavailable,
        (_, "payment_required" | "failed_precondition") | ("payment_required" | "failed_precondition", _) => {
            return LlmError::BillingRequired;
        }
        (_, "resource_exhausted" | "quota_exceeded") | ("resource_exhausted" | "quota_exceeded", _) => {
            return LlmError::QuotaExhausted { retry_after_secs };
        }
        (_, "rate_limit_exceeded" | "too_many_requests") | ("rate_limit_exceeded" | "too_many_requests", _) => {
            return LlmError::RateLimited { retry_after_secs };
        }
        (_, "authentication" | "unauthenticated" | "permission_denied")
        | ("authentication" | "unauthenticated" | "permission_denied", _) => return LlmError::Authentication,
        (_, "invalid_request" | "invalid_argument" | "not_found")
        | ("invalid_request" | "invalid_argument" | "not_found", _) => return LlmError::RequestInvalid,
        (_, "deadline_exceeded") | ("deadline_exceeded", _) => return LlmError::Timeout,
        (_, "api_error" | "internal" | "service_unavailable" | "unavailable")
        | ("api_error" | "internal" | "service_unavailable" | "unavailable", _) => return LlmError::Transport,
        _ => {}
    }

    match response.status {
        401 | 403 => LlmError::Authentication,
        402 => LlmError::BillingRequired,
        429 if provider_status == "resource_exhausted" => LlmError::QuotaExhausted { retry_after_secs },
        429 => LlmError::RateLimited { retry_after_secs },
        408 | 504 => LlmError::Timeout,
        400 | 404 | 413 | 422 => LlmError::RequestInvalid,
        500..=599 => LlmError::Transport,
        _ => LlmError::InvalidResponse,
    }
}

fn retry_delay(error: &Value) -> Option<u64> {
    let delay = error
        .get("details")?
        .as_array()?
        .iter()
        .find_map(|detail| detail.get("retryDelay").and_then(Value::as_str))?;
    let seconds = delay.trim().strip_suffix('s')?.parse::<f64>().ok()?;
    (seconds.is_finite() && seconds >= 0.0).then(|| seconds.ceil() as u64)
}

/// Serializes an `f32` as its shortest decimal (`0.2`, not `0.20000000298023224`).
/// laravel-rust 0.2.0 stopped enabling serde_json `arbitrary_precision`, which used to do this.
fn shortest_f32_json(value: f32) -> serde_json::Value {
    let widened = value.to_string().parse::<f64>().unwrap_or_else(|_| f64::from(value));
    json!(widened)
}

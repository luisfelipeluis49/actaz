//! Google Gemini chat completions through its OpenAI-compatible endpoint (Google AI Studio key).

use laravel::http::client;
use laravel::prelude::*;
use serde_json::json;

use super::{AgentCompletion, AgentMessage, BoxFuture, LlmProvider, ModelTier, ToolCall, ToolDefinition};

pub const CHAT_COMPLETIONS_URL: &str = "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions";

/// Calls Gemini with each configured model in turn until one answers.
#[derive(Clone)]
pub struct GeminiProvider {
    api_key: String,
    models: Vec<String>,
    embedding_model: String,
}

impl GeminiProvider {
    pub fn new(api_key: impl Into<String>, models: Vec<String>) -> Self {
        Self::with_embedding_model(api_key, models, DEFAULT_EMBEDDING_MODEL)
    }

    pub fn with_embedding_model(
        api_key: impl Into<String>,
        models: Vec<String>,
        embedding_model: impl Into<String>,
    ) -> Self {
        Self {
            api_key: api_key.into(),
            models,
            embedding_model: embedding_model.into(),
        }
    }

    async fn try_model(
        &self,
        model: &str,
        messages: &[AgentMessage],
        tools: &[ToolDefinition],
    ) -> Option<AgentCompletion> {
        let mut body = json!({
            "model": model,
            "messages": messages,
            "reasoning_effort": "minimal",
            "max_tokens": 1024,
            "temperature": 0.3,
        });
        if !tools.is_empty() {
            body["tools"] = serde_json::Value::Array(
                tools
                    .iter()
                    .map(|tool| {
                        json!({
                            "type": "function",
                            "function": {
                                "name": tool.name,
                                "description": tool.description,
                                "parameters": tool.parameters,
                            }
                        })
                    })
                    .collect(),
            );
            body["tool_choice"] = json!("auto");
        }

        let response = client::post(CHAT_COMPLETIONS_URL)
            .token(&self.api_key)
            .timeout(25.seconds())
            .json(body)
            .await;
        let response = match response {
            Ok(response) if response.successful() => response,
            Ok(response) => {
                tracing::warn!(model, status = %response.status(), "gemini model failed");
                return None;
            }
            Err(error) => {
                tracing::warn!(model, %error, "gemini request failed");
                return None;
            }
        };
        let body: serde_json::Value = response.json().ok()?;
        let message = body.get("choices")?.as_array()?.first()?.get("message")?;
        let content = message
            .get("content")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        let tool_calls = message
            .get("tool_calls")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|call| {
                let function = call.get("function")?;
                let name = function.get("name")?.as_str()?.to_string();
                let arguments = function.get("arguments")?;
                let arguments = match arguments {
                    serde_json::Value::String(raw) => serde_json::from_str(raw).ok()?,
                    value => value.clone(),
                };
                Some(ToolCall {
                    id: call.get("id").and_then(serde_json::Value::as_str).map(str::to_string),
                    name,
                    arguments,
                })
            })
            .collect::<Vec<_>>();
        if content.is_empty() && tool_calls.is_empty() {
            return None;
        }
        Some(AgentCompletion {
            content,
            model: model.to_string(),
            tool_calls,
            citations: Vec::new(),
        })
    }

    async fn complete_models(
        &self,
        messages: &[AgentMessage],
        tools: &[ToolDefinition],
    ) -> laravel::Result<AgentCompletion> {
        if self.api_key.trim().is_empty() {
            return Err(laravel::Error::msg("Gemini provider is not configured"));
        }
        for model in &self.models {
            if let Some(completion) = self.try_model(model, messages, tools).await {
                return Ok(completion);
            }
        }
        Err(laravel::Error::msg("no Gemini chat model answered"))
    }
}

pub const DEFAULT_EMBEDDING_MODEL: &str = "gemini-embedding-001";
pub const EMBEDDING_URL: &str = "https://generativelanguage.googleapis.com/v1beta/models";

impl LlmProvider for GeminiProvider {
    fn complete<'a>(
        &'a self,
        _tier: ModelTier,
        messages: &'a [AgentMessage],
    ) -> BoxFuture<'a, laravel::Result<AgentCompletion>> {
        Box::pin(async move { self.complete_models(messages, &[]).await })
    }

    fn complete_with_tools<'a>(
        &'a self,
        _tier: ModelTier,
        messages: &'a [AgentMessage],
        tools: &'a [ToolDefinition],
    ) -> BoxFuture<'a, laravel::Result<AgentCompletion>> {
        Box::pin(async move { self.complete_models(messages, tools).await })
    }

    fn embed<'a>(&'a self, text: &'a str) -> BoxFuture<'a, laravel::Result<Vec<f32>>> {
        Box::pin(async move {
            if self.api_key.trim().is_empty() {
                return Err(laravel::Error::msg("Gemini provider is not configured"));
            }
            let url = format!("{}/{}:embedContent", EMBEDDING_URL, self.embedding_model);
            let response = client::post(url)
                .header("x-goog-api-key", &self.api_key)
                .timeout(25.seconds())
                .json(json!({
                    "model": format!("models/{}", self.embedding_model),
                    "content": { "parts": [{ "text": text }] }
                }))
                .await?;
            if !response.successful() {
                return Err(laravel::Error::msg("Gemini embedding request failed"));
            }
            let body: serde_json::Value = response.json()?;
            body.get("embedding")
                .and_then(|embedding| embedding.get("values"))
                .and_then(serde_json::Value::as_array)
                .ok_or_else(|| laravel::Error::msg("Gemini returned an invalid embedding"))?
                .iter()
                .map(|value| {
                    value
                        .as_f64()
                        .map(|number| number as f32)
                        .ok_or_else(|| laravel::Error::msg("Gemini returned an invalid embedding value"))
                })
                .collect()
        })
    }
}

//! Google Gemini chat completions through its OpenAI-compatible endpoint (Google AI Studio key).

use laravel::http::client;
use laravel::prelude::*;
use serde_json::json;

use super::{AgentCompletion, AgentMessage, BoxFuture, LlmProvider, ModelTier};

pub const CHAT_COMPLETIONS_URL: &str = "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions";

/// Calls Gemini with each configured model in turn until one answers.
#[derive(Clone)]
pub struct GeminiProvider {
    api_key: String,
    models: Vec<String>,
}

impl GeminiProvider {
    pub fn new(api_key: impl Into<String>, models: Vec<String>) -> Self {
        Self {
            api_key: api_key.into(),
            models,
        }
    }

    async fn try_model(&self, model: &str, messages: &[AgentMessage]) -> Option<String> {
        let response = client::post(CHAT_COMPLETIONS_URL)
            .token(&self.api_key)
            .timeout(25.seconds())
            .json(json!({
                "model": model,
                "messages": messages,
                // Short institutional answers need little reasoning; without this, thinking can use up the token
                // budget and add seconds of latency.
                "reasoning_effort": "minimal",
                "max_tokens": 1024,
                "temperature": 0.3,
            }))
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
        let content = body["choices"][0]["message"]["content"].as_str()?.trim();
        (!content.is_empty()).then(|| content.to_string())
    }
}

impl LlmProvider for GeminiProvider {
    fn complete<'a>(
        &'a self,
        _tier: ModelTier,
        messages: &'a [AgentMessage],
    ) -> BoxFuture<'a, laravel::Result<AgentCompletion>> {
        Box::pin(async move {
            for model in &self.models {
                if let Some(content) = self.try_model(model, messages).await {
                    return Ok(AgentCompletion {
                        content,
                        model: model.clone(),
                        tool_calls: Vec::new(),
                        citations: Vec::new(),
                    });
                }
            }
            Err(laravel::Error::msg("no Gemini chat model answered"))
        })
    }

    fn embed<'a>(&'a self, _text: &'a str) -> BoxFuture<'a, laravel::Result<Vec<f32>>> {
        Box::pin(async { Err(laravel::Error::msg("embeddings are not supported by GeminiProvider")) })
    }
}

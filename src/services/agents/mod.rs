pub mod gemini;

use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentMessage {
    pub role: String,
    pub content: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: Option<String>,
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
pub struct AgentCompletion {
    pub content: String,
    pub model: String,
    pub tool_calls: Vec<ToolCall>,
    pub citations: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelTier {
    Fast,
    Balanced,
    Reasoning,
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Provider-agnostic LLM abstraction (see ADR 0006).
pub trait LlmProvider: Send + Sync {
    fn complete<'a>(
        &'a self,
        tier: ModelTier,
        messages: &'a [AgentMessage],
    ) -> BoxFuture<'a, laravel::Result<AgentCompletion>>;

    fn complete_with_tools<'a>(
        &'a self,
        tier: ModelTier,
        messages: &'a [AgentMessage],
        tools: &'a [ToolDefinition],
    ) -> BoxFuture<'a, laravel::Result<AgentCompletion>> {
        if tools.is_empty() {
            self.complete(tier, messages)
        } else {
            Box::pin(async { Err(laravel::Error::msg("tool calling is not supported by this provider")) })
        }
    }

    fn embed<'a>(&'a self, text: &'a str) -> BoxFuture<'a, laravel::Result<Vec<f32>>>;
}

/// Deterministic fake LLM provider for tests and offline development.
#[derive(Clone, Default)]
pub struct FakeLlmProvider;

impl LlmProvider for FakeLlmProvider {
    fn complete<'a>(
        &'a self,
        tier: ModelTier,
        messages: &'a [AgentMessage],
    ) -> BoxFuture<'a, laravel::Result<AgentCompletion>> {
        let last = messages
            .last()
            .map(|m| m.content.as_str())
            .unwrap_or_default()
            .to_string();
        let model = match tier {
            ModelTier::Fast => "fake-fast-v1",
            ModelTier::Balanced => "fake-balanced-v1",
            ModelTier::Reasoning => "fake-reasoning-v1",
        };
        Box::pin(async move {
            Ok(AgentCompletion {
                content: format!("[fake:{model}] {last}"),
                model: model.to_string(),
                tool_calls: Vec::new(),
                citations: Vec::new(),
            })
        })
    }

    fn embed<'a>(&'a self, text: &'a str) -> BoxFuture<'a, laravel::Result<Vec<f32>>> {
        let len = text.len() as f32;
        Box::pin(async move { Ok(vec![len, 1.0, 0.0]) })
    }
}

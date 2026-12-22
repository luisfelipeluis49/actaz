//! Deterministic automatic model selection and routing policy (#55, ADR 0055).
//!
//! Kept outside `src/services/agents/` and strictly data-agnostic: accepts only coarse
//! routing features, firm settings, and firm-scoped monthly token usage.

use std::time::{Duration, Instant};

use laravel::db;
use laravel::model::create;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::models::{AiUsageEvent, Firm};
use crate::services::agent_runtime::SubagentType;
use crate::services::agents::{
    AgentCompletion, AgentMessage, AgentTurn, CompletionOptions, CompletionRequest, LlmError, LlmProvider, MessageRole,
    ModelTier,
};

mod classify;
mod types;

pub use classify::*;
pub use types::*;

pub const DEFAULT_LARGE_INPUT_CHARS: usize = 12_000;

pub const DEFAULT_MULTI_STEP_THRESHOLD: usize = 4;

/// Records token usage for an LLM call outside the agent runtime (e.g. transcription, document validation).
pub async fn record_usage_event(
    firm_id: i64,
    purpose: &RoutingPurpose,
    tier: ModelTier,
    model: Option<&str>,
    total_tokens: u64,
) -> laravel::Result<()> {
    create!(AiUsageEvent {
        firm_id: firm_id,
        purpose: purpose.as_str(),
        tier: tier_label(tier).to_string(),
        model: model.map(str::to_string),
        total_tokens: total_tokens.min(i64::MAX as u64) as i64,
        created_at: laravel::now().timestamp(),
    })
    .await?;
    Ok(())
}

/// Deterministic output of `select(...)` for a single LLM call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoutingDecision {
    pub tier: ModelTier,
    pub requested_tier: ModelTier,
    pub reason_code: &'static str,
    pub capped: bool,
    pub degraded: bool,
    pub escalated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoutingBlocked {
    MonthlyBudgetExhausted,
    MultimodalUnsupportedWithinCap,
}

impl RoutingBlocked {
    pub const fn error_code(self) -> &'static str {
        match self {
            Self::MonthlyBudgetExhausted => "monthly_budget_exhausted",
            Self::MultimodalUnsupportedWithinCap => "multimodal_tier_blocked",
        }
    }

    pub const fn pt_br_message(self) -> &'static str {
        match self {
            Self::MonthlyBudgetExhausted => {
                "O orçamento mensal de tokens de IA do escritório foi atingido e esta operação não permite degradação."
            }
            Self::MultimodalUnsupportedWithinCap => {
                "Nenhum modelo permitido pelos limites de IA do escritório suporta anexos multimodais."
            }
        }
    }
}

pub const fn tier_label(tier: ModelTier) -> &'static str {
    match tier {
        ModelTier::Fast => "fast",
        ModelTier::Balanced => "balanced",
        ModelTier::Reasoning => "reasoning",
    }
}

pub fn parse_tier(value: &str) -> Option<ModelTier> {
    match value.trim() {
        "fast" => Some(ModelTier::Fast),
        "balanced" => Some(ModelTier::Balanced),
        "reasoning" => Some(ModelTier::Reasoning),
        _ => None,
    }
}

const fn tier_index(tier: ModelTier) -> usize {
    match tier {
        ModelTier::Fast => 0,
        ModelTier::Balanced => 1,
        ModelTier::Reasoning => 2,
    }
}

const fn next_tier_up(tier: ModelTier) -> ModelTier {
    match tier {
        ModelTier::Fast => ModelTier::Balanced,
        ModelTier::Balanced | ModelTier::Reasoning => ModelTier::Reasoning,
    }
}

/// Default routing table documented in ADR 0055.
fn default_rule(purpose: &RoutingPurpose, features: &RoutingFeatures) -> (ModelTier, &'static str) {
    let complex = features.classified_complexity == Some(PromptComplexity::Complexo);
    match purpose {
        RoutingPurpose::Classificador => (ModelTier::Fast, "default_classifier"),
        RoutingPurpose::ValidacaoDocumento => (ModelTier::Fast, "default_document_check"),
        RoutingPurpose::Transcricao => (ModelTier::Fast, "default_transcription"),
        RoutingPurpose::Orquestrador if complex => (ModelTier::Reasoning, "classifier_complex_orchestrator"),
        RoutingPurpose::Orquestrador => (ModelTier::Balanced, "default_orchestrator"),
        RoutingPurpose::Sintetizador if complex => (ModelTier::Reasoning, "classifier_complex_synthesiser"),
        RoutingPurpose::Sintetizador => (ModelTier::Balanced, "default_synthesiser"),
        RoutingPurpose::Subagente(_) => subagent_rule(features),
        RoutingPurpose::Outro if features.has_attachments => (ModelTier::Balanced, "default_multimodal"),
        RoutingPurpose::Outro => (ModelTier::Balanced, "default_other"),
    }
}

fn subagent_rule(features: &RoutingFeatures) -> (ModelTier, &'static str) {
    if features.has_attachments {
        (ModelTier::Balanced, "default_multimodal")
    } else if features.classified_complexity == Some(PromptComplexity::Complexo) {
        (ModelTier::Balanced, "classifier_complex_subagent")
    } else if features.estimated_input_chars >= DEFAULT_LARGE_INPUT_CHARS {
        (ModelTier::Balanced, "default_large_input")
    } else if features.tool_steps_used >= DEFAULT_MULTI_STEP_THRESHOLD {
        (ModelTier::Balanced, "default_multi_step")
    } else {
        (ModelTier::Fast, "default_subagent_lookup")
    }
}

fn find_multimodal_tier_within_cap(
    features: &RoutingFeatures,
    preferred: ModelTier,
    max_tier: ModelTier,
) -> Option<ModelTier> {
    let max_idx = tier_index(max_tier);
    let pref_idx = tier_index(preferred);
    // Prefer the closest tier >= preferred within cap, otherwise the highest tier <= preferred.
    (pref_idx..=max_idx)
        .chain((0..pref_idx.min(max_idx + 1)).rev())
        .map(|idx| match idx {
            0 => ModelTier::Fast,
            1 => ModelTier::Balanced,
            _ => ModelTier::Reasoning,
        })
        .find(|&t| features.tier_supports_multimodal(t))
}

/// Tier to switch to when attachments need multimodal support the current tier lacks (`None` = no switch).
fn multimodal_switch(
    features: &RoutingFeatures,
    tier: ModelTier,
    cap: ModelTier,
) -> Result<Option<ModelTier>, RoutingBlocked> {
    if !features.has_attachments || features.tier_supports_multimodal(tier) {
        return Ok(None);
    }
    find_multimodal_tier_within_cap(features, tier, cap)
        .map(Some)
        .ok_or(RoutingBlocked::MultimodalUnsupportedWithinCap)
}

/// True when the exhausted monthly budget degrades the call to Fast; blocks when it cannot.
fn budget_degrades(
    features: &RoutingFeatures,
    firm_settings: &FirmRoutingSettings,
    usage: &FirmMonthlyUsage,
) -> Result<bool, RoutingBlocked> {
    let Some(budget) = firm_settings.monthly_token_budget else {
        return Ok(false);
    };
    if usage.tokens_used < budget {
        return Ok(false);
    }
    if features.is_read_only && (!features.has_attachments || features.tier_supports_multimodal(ModelTier::Fast)) {
        Ok(true)
    } else {
        Err(RoutingBlocked::MonthlyBudgetExhausted)
    }
}

/// Explicit user mode, otherwise the default rule.
fn base_choice(purpose: &RoutingPurpose, features: &RoutingFeatures) -> (ModelTier, &'static str) {
    match features.user_mode {
        Some(UserRoutingMode::Rapido) => (ModelTier::Fast, "user_mode_fast"),
        Some(UserRoutingMode::Equilibrado) => (ModelTier::Balanced, "user_mode_balanced"),
        Some(UserRoutingMode::RaciocinioProfundo) => (ModelTier::Reasoning, "user_mode_reasoning"),
        None | Some(UserRoutingMode::Automatico) => default_rule(purpose, features),
    }
}

/// Deterministically selects the model tier for a single LLM call.
pub fn select(
    purpose: &RoutingPurpose,
    features: &RoutingFeatures,
    firm_settings: &FirmRoutingSettings,
    usage: &FirmMonthlyUsage,
) -> Result<RoutingDecision, RoutingBlocked> {
    // Steps: base choice, escalation, multimodal safety, firm cap, monthly budget.
    let (mut tier, mut reason_code) = base_choice(purpose, features);
    let escalated = features.retry_count > 0;
    if escalated {
        (tier, reason_code) = (next_tier_up(tier), "escalated_after_failure");
    }
    if let Some(capable) = multimodal_switch(features, tier, ModelTier::Reasoning)? {
        (tier, reason_code) = (capable, "multimodal_requires_capable_tier");
    }
    let requested_tier = tier;
    let mut capped = tier_index(tier) > tier_index(firm_settings.max_tier);
    if capped {
        (tier, reason_code) = (firm_settings.max_tier, "capped_by_firm_max_tier");
    }
    if let Some(capable) = multimodal_switch(features, tier, firm_settings.max_tier)? {
        tier = capable;
        capped |= tier_index(tier) < tier_index(requested_tier);
        reason_code = "multimodal_requires_capable_tier";
    }
    let degraded = budget_degrades(features, firm_settings, usage)?;
    if degraded {
        (tier, reason_code) = (ModelTier::Fast, "degraded_budget_exhausted");
    }
    Ok(RoutingDecision {
        tier,
        requested_tier,
        reason_code,
        capped,
        degraded,
        escalated,
    })
}

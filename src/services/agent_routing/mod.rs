//! Deterministic automatic model selection and routing policy (#55, ADR 0055).
//!
//! Kept outside `src/services/agents/` and strictly data-agnostic: accepts only coarse
//! routing features, firm settings, and firm-scoped monthly token usage.

use std::time::Instant;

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

pub const DEFAULT_LARGE_INPUT_CHARS: usize = 12_000;
pub const DEFAULT_MULTI_STEP_THRESHOLD: usize = 4;

/// Fixed routing purpose for every LLM call in the ERP.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoutingPurpose {
    Orquestrador,
    Sintetizador,
    Subagente(SubagentType),
    Classificador,
    ValidacaoDocumento,
    Transcricao,
    Outro,
}

impl RoutingPurpose {
    pub fn as_str(&self) -> String {
        match self {
            Self::Orquestrador => "orquestrador".to_string(),
            Self::Sintetizador => "sintetizador".to_string(),
            Self::Subagente(kind) => format!("subagente({})", kind.as_str()),
            Self::Classificador => "classificador".to_string(),
            Self::ValidacaoDocumento => "validacao_documento".to_string(),
            Self::Transcricao => "transcricao".to_string(),
            Self::Outro => "outro".to_string(),
        }
    }
}

/// Optional user-selected mode on the Assistente page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UserRoutingMode {
    #[default]
    Automatico,
    Rapido,
    Equilibrado,
    RaciocinioProfundo,
}

impl UserRoutingMode {
    pub fn from_str_name(value: &str) -> Option<Self> {
        match value.trim() {
            "" | "automatico" => Some(Self::Automatico),
            "rapido" => Some(Self::Rapido),
            "equilibrado" => Some(Self::Equilibrado),
            "raciocinio_profundo" => Some(Self::RaciocinioProfundo),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Automatico => "automatico",
            Self::Rapido => "rapido",
            Self::Equilibrado => "equilibrado",
            Self::RaciocinioProfundo => "raciocinio_profundo",
        }
    }

    pub const fn explicit_tier(self) -> Option<ModelTier> {
        match self {
            Self::Automatico => None,
            Self::Rapido => Some(ModelTier::Fast),
            Self::Equilibrado => Some(ModelTier::Balanced),
            Self::RaciocinioProfundo => Some(ModelTier::Reasoning),
        }
    }
}

/// Optional complexity classification from the `classificador` Fast call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptComplexity {
    Simples,
    Moderado,
    Complexo,
}

/// Coarse, non-sensitive features used to route a single LLM call.
#[derive(Clone, Debug)]
pub struct RoutingFeatures {
    pub estimated_input_chars: usize,
    pub has_attachments: bool,
    pub tool_steps_used: usize,
    pub retry_count: usize,
    pub user_mode: Option<UserRoutingMode>,
    pub is_read_only: bool,
    pub classified_complexity: Option<PromptComplexity>,
    /// Per-tier multimodal support `[Fast, Balanced, Reasoning]`.
    pub supports_multimodal_per_tier: [bool; 3],
}

impl Default for RoutingFeatures {
    fn default() -> Self {
        Self {
            estimated_input_chars: 0,
            has_attachments: false,
            tool_steps_used: 0,
            retry_count: 0,
            user_mode: None,
            is_read_only: true,
            classified_complexity: None,
            supports_multimodal_per_tier: [true, true, true],
        }
    }
}

impl RoutingFeatures {
    pub const fn tier_supports_multimodal(&self, tier: ModelTier) -> bool {
        self.supports_multimodal_per_tier[tier_index(tier)]
    }
}

/// Firm-level AI routing limits configured by an administrator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirmRoutingSettings {
    pub max_tier: ModelTier,
    pub monthly_token_budget: Option<u64>,
    pub classifier_enabled: bool,
}

impl Default for FirmRoutingSettings {
    fn default() -> Self {
        Self {
            max_tier: ModelTier::Reasoning,
            monthly_token_budget: None,
            classifier_enabled: false,
        }
    }
}

impl FirmRoutingSettings {
    pub fn from_firm(firm: &Firm) -> Self {
        let Some(identity) = firm.public_site_identity.as_ref() else {
            return Self::default();
        };
        Self {
            max_tier: identity.effective_ai_max_tier(),
            monthly_token_budget: identity.ai_monthly_token_budget,
            classifier_enabled: identity.ai_classifier_enabled,
        }
    }
}

/// Firm-scoped monthly token usage aggregated from `agent_messages` and `ai_usage_events`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FirmMonthlyUsage {
    pub tokens_used: u64,
}

impl FirmMonthlyUsage {
    /// Loads the firm's token usage for the current `America/Sao_Paulo` calendar month.
    pub async fn load(firm_id: i64) -> laravel::Result<Self> {
        Self::load_at(firm_id, laravel::now().timestamp()).await
    }

    /// Loads the firm's token usage for the `America/Sao_Paulo` calendar month containing `now_ts`.
    pub async fn load_at(firm_id: i64, now_ts: Timestamp) -> laravel::Result<Self> {
        let messages_total: Option<i64> = db::query!(
            "SELECT COALESCE(SUM(COALESCE(total_tokens, 0)), 0)::BIGINT
             FROM agent_messages
             WHERE firm_id = {firm_id}
               AND created_at >= (date_trunc('month', {now_ts}::timestamptz AT TIME ZONE 'America/Sao_Paulo') AT TIME ZONE 'America/Sao_Paulo')"
        )
        .scalar()
        .await?;
        let events_total: Option<i64> = db::query!(
            "SELECT COALESCE(SUM(total_tokens), 0)::BIGINT
             FROM ai_usage_events
             WHERE firm_id = {firm_id}
               AND created_at >= (date_trunc('month', {now_ts}::timestamptz AT TIME ZONE 'America/Sao_Paulo') AT TIME ZONE 'America/Sao_Paulo')"
        )
        .scalar()
        .await?;
        let total = messages_total
            .unwrap_or(0)
            .max(0)
            .saturating_add(events_total.unwrap_or(0).max(0));
        Ok(Self {
            tokens_used: total as u64,
        })
    }
}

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
    match purpose {
        RoutingPurpose::Classificador => (ModelTier::Fast, "default_classifier"),
        RoutingPurpose::ValidacaoDocumento => (ModelTier::Fast, "default_document_check"),
        RoutingPurpose::Transcricao => (ModelTier::Fast, "default_transcription"),
        RoutingPurpose::Orquestrador => {
            if features.classified_complexity == Some(PromptComplexity::Complexo) {
                (ModelTier::Reasoning, "classifier_complex_orchestrator")
            } else {
                (ModelTier::Balanced, "default_orchestrator")
            }
        }
        RoutingPurpose::Sintetizador => {
            if features.classified_complexity == Some(PromptComplexity::Complexo) {
                (ModelTier::Reasoning, "classifier_complex_synthesiser")
            } else {
                (ModelTier::Balanced, "default_synthesiser")
            }
        }
        RoutingPurpose::Subagente(_) => {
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
        RoutingPurpose::Outro => {
            if features.has_attachments {
                (ModelTier::Balanced, "default_multimodal")
            } else {
                (ModelTier::Balanced, "default_other")
            }
        }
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

/// Deterministically selects the model tier for a single LLM call.
pub fn select(
    purpose: &RoutingPurpose,
    features: &RoutingFeatures,
    firm_settings: &FirmRoutingSettings,
    usage: &FirmMonthlyUsage,
) -> Result<RoutingDecision, RoutingBlocked> {
    // 1. Default rule or explicit user mode.
    let (mut tier, mut reason_code) = match features.user_mode {
        Some(UserRoutingMode::Rapido) => (ModelTier::Fast, "user_mode_fast"),
        Some(UserRoutingMode::Equilibrado) => (ModelTier::Balanced, "user_mode_balanced"),
        Some(UserRoutingMode::RaciocinioProfundo) => (ModelTier::Reasoning, "user_mode_reasoning"),
        None | Some(UserRoutingMode::Automatico) => default_rule(purpose, features),
    };

    // 2. Escalation after failure (at most once per subtask/call).
    let escalated = features.retry_count > 0;
    if escalated {
        tier = next_tier_up(tier);
        reason_code = "escalated_after_failure";
    }

    // 3. Multimodal safety: never route multimodal input to a non-multimodal tier.
    if features.has_attachments && !features.tier_supports_multimodal(tier) {
        if let Some(capable) = find_multimodal_tier_within_cap(features, tier, ModelTier::Reasoning) {
            tier = capable;
            reason_code = "multimodal_requires_capable_tier";
        } else {
            return Err(RoutingBlocked::MultimodalUnsupportedWithinCap);
        }
    }

    let requested_tier = tier;

    // 4. Firm max-tier cap.
    let mut capped = false;
    if tier_index(tier) > tier_index(firm_settings.max_tier) {
        tier = firm_settings.max_tier;
        capped = true;
        reason_code = "capped_by_firm_max_tier";
    }

    // Re-verify multimodal support after capping.
    if features.has_attachments && !features.tier_supports_multimodal(tier) {
        if let Some(capable) = find_multimodal_tier_within_cap(features, tier, firm_settings.max_tier) {
            tier = capable;
            if tier != requested_tier && tier_index(tier) < tier_index(requested_tier) {
                capped = true;
            }
            reason_code = "multimodal_requires_capable_tier";
        } else {
            return Err(RoutingBlocked::MultimodalUnsupportedWithinCap);
        }
    }

    // 5. Firm monthly token budget check.
    let mut degraded = false;
    if let Some(budget) = firm_settings.monthly_token_budget
        && usage.tokens_used >= budget
    {
        if features.is_read_only && (!features.has_attachments || features.tier_supports_multimodal(ModelTier::Fast)) {
            tier = ModelTier::Fast;
            degraded = true;
            reason_code = "degraded_budget_exhausted";
        } else {
            return Err(RoutingBlocked::MonthlyBudgetExhausted);
        }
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

/// Optional Fast structured-output classifier on user prompt text only (never case data).
#[derive(Deserialize)]
struct RawComplexity {
    complexity: String,
}

pub struct ClassifierCallOutcome {
    pub complexity: PromptComplexity,
    pub decision: RoutingDecision,
    pub completion: AgentCompletion,
    pub latency_ms: i64,
}

pub struct ClassifierCallFailure {
    pub decision: RoutingDecision,
    pub latency_ms: i64,
    pub error: LlmError,
}

pub async fn classify_prompt(
    provider: &dyn LlmProvider,
    prompt: &str,
    has_attachments: bool,
    firm_settings: &FirmRoutingSettings,
    usage: &FirmMonthlyUsage,
) -> Result<ClassifierCallOutcome, ClassifierCallFailure> {
    let features = RoutingFeatures {
        estimated_input_chars: prompt.len(),
        has_attachments: false, // Classifier inspects user prompt text only, never attachments or case data.
        is_read_only: true,
        ..Default::default()
    };
    let decision =
        select(&RoutingPurpose::Classificador, &features, firm_settings, usage).map_err(|_| ClassifierCallFailure {
            decision: RoutingDecision {
                tier: ModelTier::Fast,
                requested_tier: ModelTier::Fast,
                reason_code: "default_classifier",
                capped: false,
                degraded: false,
                escalated: false,
            },
            latency_ms: 0,
            error: LlmError::RequestInvalid,
        })?;

    let request = CompletionRequest {
        tier: decision.tier,
        turns: vec![
            AgentTurn::Message(AgentMessage::text(
                MessageRole::System,
                "Classifique a complexidade da solicitação jurídica apenas pelo texto do pedido. \
                 Responda exclusivamente em JSON válido: {\"complexity\":\"simples\"|\"moderado\"|\"complexo\"}.",
            )),
            AgentTurn::Message(AgentMessage::text(
                MessageRole::User,
                format!(
                    "Solicitação (anexos={has_attachments}, tamanho={}): {prompt}",
                    prompt.len()
                ),
            )),
        ],
        tools: Vec::new(),
        options: CompletionOptions {
            max_output_tokens: Some(64),
            response_mime_type: Some("application/json".to_string()),
            response_schema: Some(json!({
                "type": "object",
                "properties": {
                    "complexity": {
                        "type": "string",
                        "enum": ["simples", "moderado", "complexo"]
                    }
                },
                "required": ["complexity"]
            })),
            ..Default::default()
        },
    };

    let started = Instant::now();
    let completion = match Box::pin(provider.complete(&request)).await {
        Ok(c) => c,
        Err(error) => {
            return Err(ClassifierCallFailure {
                decision,
                latency_ms: started.elapsed().as_millis() as i64,
                error,
            });
        }
    };
    let latency_ms = started.elapsed().as_millis() as i64;

    let complexity = match serde_json::from_str::<RawComplexity>(completion.content.trim()) {
        Ok(parsed) => match parsed.complexity.trim() {
            "simples" => PromptComplexity::Simples,
            "complexo" => PromptComplexity::Complexo,
            _ => PromptComplexity::Moderado,
        },
        Err(_) => PromptComplexity::Moderado,
    };

    Ok(ClassifierCallOutcome {
        complexity,
        decision,
        completion,
        latency_ms,
    })
}

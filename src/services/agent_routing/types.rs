use super::*;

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

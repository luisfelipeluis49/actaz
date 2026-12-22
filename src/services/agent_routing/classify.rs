use super::*;

/// The classifier only refines the choice of the model, so a run does not wait longer for it.
const CLASSIFIER_BUDGET: Duration = Duration::from_secs(10);

/// Optional Fast structured-output classifier on user prompt text only (never case data).
#[derive(Deserialize)]
struct RawComplexity {
    pub(super) complexity: String,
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
    let decision = select(&RoutingPurpose::Classificador, &features, firm_settings, usage)
        .map_err(|_| default_classifier_failure())?;
    let request = classifier_request(decision.tier, prompt, has_attachments);

    let started = Instant::now();
    let result = Box::pin(provider.complete(&request)).await;
    let latency_ms = started.elapsed().as_millis() as i64;
    match result {
        Ok(completion) => Ok(ClassifierCallOutcome {
            complexity: parse_complexity(&completion.content),
            decision,
            completion,
            latency_ms,
        }),
        Err(error) => Err(ClassifierCallFailure {
            decision,
            latency_ms,
            error,
        }),
    }
}

fn default_classifier_failure() -> ClassifierCallFailure {
    ClassifierCallFailure {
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
    }
}

fn classifier_request(tier: ModelTier, prompt: &str, has_attachments: bool) -> CompletionRequest {
    CompletionRequest {
        tier,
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
            // One word of JSON, but the thoughts before it count too.
            max_output_tokens: Some(1024),
            budget: Some(CLASSIFIER_BUDGET),
            response_mime_type: Some("application/json".to_string()),
            response_schema: Some(complexity_schema()),
            ..Default::default()
        },
    }
}

fn complexity_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "properties": {
            "complexity": {
                "type": "string",
                "enum": ["simples", "moderado", "complexo"]
            }
        },
        "required": ["complexity"]
    })
}

fn parse_complexity(content: &str) -> PromptComplexity {
    match serde_json::from_str::<RawComplexity>(content.trim()) {
        Ok(parsed) => match parsed.complexity.trim() {
            "simples" => PromptComplexity::Simples,
            "complexo" => PromptComplexity::Complexo,
            _ => PromptComplexity::Moderado,
        },
        Err(_) => PromptComplexity::Moderado,
    }
}

use super::*;

/// Optional Fast structured-output classifier on user prompt text only (never case data).
#[derive(Deserialize)]
pub(super) struct RawComplexity {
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

//! Shared plumbing for single-shot LLM stages: routing helpers, timeout-bounded calls and the
//! persistence of one `agent_messages` row per call.

use super::*;

/// Who is speaking, for which run/subtask and under which routing decision.
pub(super) struct MessageCtx<'a> {
    pub(super) run: &'a AgentRun,
    pub(super) subtask_id: Option<i64>,
    pub(super) role: &'a str,
    pub(super) purpose: &'a str,
    pub(super) decision: &'a RoutingDecision,
    pub(super) attachments_json: Option<String>,
}

#[derive(Default)]
struct MessageBody {
    content: String,
    provider: Option<String>,
    model: Option<String>,
    fallback_used: bool,
    finish_reason: Option<String>,
    input_tokens: Option<i64>,
    output_tokens: Option<i64>,
    thought_tokens: Option<i64>,
    total_tokens: Option<i64>,
    latency_ms: i64,
    request_id: Option<String>,
}

impl MessageCtx<'_> {
    pub(super) async fn record_failure(&self, latency_ms: i64, finish_reason: &str) -> laravel::Result<()> {
        let body = MessageBody {
            finish_reason: Some(finish_reason.to_string()),
            latency_ms,
            ..Default::default()
        };
        Box::pin(self.insert(body)).await
    }

    pub(super) async fn record_completion(
        &self,
        completion: &AgentCompletion,
        latency_ms: i64,
        tokens_used: &AtomicU64,
    ) -> laravel::Result<()> {
        let usage = completion.usage.as_ref();
        tokens_used.fetch_add(usage.and_then(|u| u.total_tokens).unwrap_or(0), Ordering::Relaxed);
        let body = MessageBody {
            content: completion.content.clone(),
            provider: Some(completion.provider.clone()),
            model: Some(completion.model.clone()),
            fallback_used: did_fallback(self.decision.tier, completion),
            finish_reason: completion.finish_reason.clone(),
            input_tokens: usage.and_then(|u| u.input_tokens).map(|v| v as i64),
            output_tokens: usage.and_then(|u| u.output_tokens).map(|v| v as i64),
            thought_tokens: usage.and_then(|u| u.thought_tokens).map(|v| v as i64),
            total_tokens: usage.and_then(|u| u.total_tokens).map(|v| v as i64),
            latency_ms,
            request_id: completion.request_id.clone(),
        };
        Box::pin(self.insert(body)).await
    }

    /// Stores the message, without what it says when the run's contact was erased while the model answered.
    #[inline(never)]
    async fn insert(&self, mut body: MessageBody) -> laravel::Result<()> {
        let run = self.run;
        let mut attachments_json = self.attachments_json.clone();
        db::transaction(async |tx| {
            let erased = agent_run_control::erased_placeholder(tx, run.firm_id, run.id, run.contact_id).await?;
            if let Some(placeholder) = erased {
                body.content = placeholder;
                attachments_json = None;
            }
            self.insert_row(body, attachments_json).await
        })
        .await
    }

    async fn insert_row(&self, body: MessageBody, attachments_json: Option<String>) -> laravel::Result<()> {
        let (run, decision) = (self.run, self.decision);
        create!(AgentMessageRecord {
            firm_id: run.firm_id,
            session_id: run.session_id,
            run_id: run.id,
            subtask_id: self.subtask_id,
            role: self.role.to_string(),
            content_encrypted: from_outside(body.content),
            provider: body.provider,
            model: body.model,
            tier: Some(agent_routing::tier_label(decision.tier).to_string()),
            requested_tier: Some(agent_routing::tier_label(decision.requested_tier).to_string()),
            routing_purpose: Some(self.purpose.to_string()),
            routing_reason_code: Some(decision.reason_code.to_string()),
            routing_capped: decision.capped,
            routing_degraded: decision.degraded,
            routing_escalated: decision.escalated,
            fallback_used: body.fallback_used,
            finish_reason: body.finish_reason,
            input_tokens: body.input_tokens,
            output_tokens: body.output_tokens,
            thought_tokens: body.thought_tokens,
            total_tokens: body.total_tokens,
            latency_ms: Some(body.latency_ms),
            request_id: body.request_id,
            attachments_json: attachments_json,
            created_at: laravel::now().timestamp(),
        })
        .await?;
        Ok(())
    }
}

pub(super) fn live_usage(base: &FirmMonthlyUsage, run_tokens: &AtomicU64) -> FirmMonthlyUsage {
    FirmMonthlyUsage {
        tokens_used: base.tokens_used.saturating_add(run_tokens.load(Ordering::Relaxed)),
    }
}

pub(super) fn did_fallback(chosen_tier: ModelTier, completion: &AgentCompletion) -> bool {
    if completion.provider == "gemini" {
        let config = laravel::config();
        let gemini = config.section::<Gemini>();
        let expected = match chosen_tier {
            ModelTier::Fast => gemini.fast_model(),
            ModelTier::Balanced => gemini.balanced_model(),
            ModelTier::Reasoning => gemini.reasoning_model(),
        };
        return completion.model != expected;
    }
    completion.model.contains("fallback")
}

/// Routing features of a run-level stage (`retry_count` is only non-zero for subagent retries).
pub(super) fn stage_features(
    routing: &RunRoutingContext,
    estimated_input_chars: usize,
    has_attachments: bool,
    retry_count: usize,
) -> RoutingFeatures {
    RoutingFeatures {
        estimated_input_chars,
        has_attachments,
        tool_steps_used: 0,
        retry_count,
        user_mode: routing.user_mode,
        is_read_only: routing.is_read_only,
        classified_complexity: routing.classified_complexity,
        ..Default::default()
    }
}

/// Time left for a stage, or the run-level error code when the token or time budget is spent.
pub(super) fn stage_remaining(
    budgets: &RuntimeBudgets,
    tokens_used: &AtomicU64,
    deadline: Instant,
) -> Result<Duration, String> {
    if tokens_used.load(Ordering::Relaxed) >= budgets.token_budget {
        return Err("token_budget_exceeded".to_string());
    }
    deadline
        .checked_duration_since(Instant::now())
        .ok_or_else(|| "time_budget_exceeded".to_string())
}

/// The request with the limits of a call inside a run: a second less than is left, so that the provider's own answer
/// comes before the deadline, and output enough for the thoughts.
pub(super) fn in_run(mut request: CompletionRequest, remaining: Duration) -> CompletionRequest {
    let options = &mut request.options;
    options.budget = Some(JOB_CALL_BUDGET.min(remaining.saturating_sub(Duration::from_secs(1))));
    options.max_output_tokens = options.max_output_tokens.max(Some(CALL_OUTPUT_TOKENS));
    request
}

pub(super) fn select_stage_decision(
    purpose: &RoutingPurpose,
    routing: &RunRoutingContext,
    tokens_used: &AtomicU64,
    input_chars: usize,
    has_attachments: bool,
) -> Result<RoutingDecision, String> {
    let features = stage_features(routing, input_chars, has_attachments, 0);
    let usage_now = live_usage(&routing.usage, tokens_used);
    agent_routing::select(purpose, &features, &routing.firm_settings, &usage_now)
        .map_err(|blocked| blocked.error_code().to_string())
}

/// Keeps a stage from calling the model for a run that was stopped or timed out. Its error code is never stored:
/// failing a run needs it to be still running.
pub(super) async fn ensure_stage_active(run: &AgentRun) -> Result<(), String> {
    match is_running(run).await {
        Ok(true) => Ok(()),
        Ok(false) => Err("stopped".to_string()),
        Err(_) => Err("persistence_error".to_string()),
    }
}

/// Calls the provider within `remaining`, records the message (or the failure) and returns the
/// completion text; errors are run-level error codes. An answer cut at the output limit is an error.
pub(super) async fn complete_stage(
    provider: &dyn LlmProvider,
    ctx: &MessageCtx<'_>,
    request: CompletionRequest,
    remaining: Duration,
    tokens_used: &AtomicU64,
) -> Result<String, String> {
    Box::pin(ensure_stage_active(ctx.run)).await?;
    let call_started = Instant::now();
    let request = in_run(request, remaining);
    let outcome = Box::pin(tokio::time::timeout(remaining, provider.complete(&request))).await;
    let latency_ms = call_started.elapsed().as_millis() as i64;
    let (finish_reason, code) = match outcome {
        Ok(Ok(completion)) => {
            Box::pin(ctx.record_completion(&completion, latency_ms, tokens_used))
                .await
                .map_err(|_| "persistence_error".to_string())?;
            let whole = completion.whole().map_err(|error| error.run_error_code().to_string())?;
            return Ok(whole.content);
        }
        Ok(Err(error)) => (error.word(), error.run_error_code()),
        Err(_) => ("timeout", "time_budget_exceeded"),
    };
    let _ = Box::pin(ctx.record_failure(latency_ms, finish_reason)).await;
    Err(code.to_string())
}

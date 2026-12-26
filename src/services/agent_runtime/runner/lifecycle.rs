use super::*;

/// The run while it is still `running`. Every write that parks or ends a run goes through it, so a late result never
/// overwrites a run that was stopped or timed out meanwhile (ADR 0083).
fn while_running(run: &AgentRun) -> db::Builder<AgentRun> {
    AgentRun::query()
        .filter(AgentRun::firm_id.eq(run.firm_id) & AgentRun::id.eq(run.id) & AgentRun::status.eq(RUN_STATUS_RUNNING))
}

/// Whether the run may go on; asked before every model call, tool call and stage.
pub(super) async fn is_running(run: &AgentRun) -> laravel::Result<bool> {
    while_running(run).exists().await
}

/// Locks the run for this transaction; `false` when it was stopped or timed out meanwhile.
async fn lock_while_running(tx: &mut db::Transaction<'_>, run: &AgentRun) -> laravel::Result<bool> {
    let locked = tx
        .query("SELECT id FROM agent_runs WHERE firm_id = $1 AND id = $2 AND status = $3 FOR UPDATE")
        .bind(run.firm_id)
        .bind(run.id)
        .bind(RUN_STATUS_RUNNING)
        .scalar::<i64>()
        .await?;
    Ok(locked.is_some())
}

/// Starts the run. Without a question that can be read there is nothing to ask a model.
async fn started_with_question(run: &mut AgentRun, tokens_used: &AtomicU64) -> laravel::Result<bool> {
    if !persist_run_start(run).await? {
        return Ok(false);
    }
    if run.prompt_encrypted.is_unreadable() {
        mark_run_failed(run, "unreadable_prompt", tokens_used.load(Ordering::Relaxed)).await?;
        return Ok(false);
    }
    Ok(true)
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn prepare_and_orchestrate<'a>(
    provider: &'a dyn LlmProvider,
    user: &'a User,
    run: &'a mut AgentRun,
    prompt: &'a str,
    linked_case_id: Option<i64>,
    budgets: &'a RuntimeBudgets,
    routing: &'a mut RunRoutingContext,
    tokens_used: &'a Arc<AtomicU64>,
    deadline: Instant,
) -> Pin<Box<dyn Future<Output = laravel::Result<Option<OrchestratedRun>>> + Send + 'a>> {
    Box::pin(async move {
        if !Box::pin(started_with_question(run, tokens_used)).await? {
            return Ok(None);
        }
        let Some(attachments) = Box::pin(attachments_or_fail(user, run, tokens_used)).await? else {
            return Ok(None);
        };
        let prepared = Box::pin(prepare_plan(
            provider,
            run,
            prompt,
            linked_case_id,
            &attachments,
            budgets,
            routing,
            tokens_used,
            deadline,
        ))
        .await?;
        let Some(prepared) = prepared else {
            return Ok(None);
        };
        let Some(subtasks) = Box::pin(create_subtasks(run, prepared.subtasks)).await? else {
            run.refresh().await?;
            return Ok(None);
        };
        Ok(Some((attachments, subtasks, prepared.allow_proposals)))
    })
}

/// The run's attachments; marks the run failed and returns `None` when they cannot be loaded.
async fn attachments_or_fail(
    user: &User,
    run: &mut AgentRun,
    tokens_used: &AtomicU64,
) -> laravel::Result<Option<LoadedAttachments>> {
    match load_run_attachments(user, run).await {
        Ok(loaded) => Ok(Some(loaded)),
        Err(code) => {
            mark_run_failed(run, &code, tokens_used.load(Ordering::Relaxed)).await?;
            Ok(None)
        }
    }
}

/// Creates the planned subtasks, or none when the run was stopped meanwhile. The run stays locked while they are
/// created, so a stop either comes first or finds them all to close.
async fn create_subtasks(
    run: &AgentRun,
    plan: Vec<SubtaskPlan>,
) -> laravel::Result<Option<Vec<(AgentSubtask, SubtaskPlan)>>> {
    db::transaction(async |tx| {
        if !lock_while_running(tx, run).await? {
            return Ok(None);
        }
        let mut subtasks = Vec::with_capacity(plan.len());
        for item in plan {
            let subtask = create!(AgentSubtask {
                firm_id: run.firm_id,
                run_id: run.id,
                agent_type: item.agent_type.as_str().to_string(),
                status: SUBTASK_STATUS_QUEUED.to_string(),
                objective_encrypted: from_outside(item.objective.clone()),
                steps_used: 0,
                tokens_used: 0,
            })
            .await?;
            subtasks.push((subtask, item));
        }
        Ok(Some(subtasks))
    })
    .await
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn synthesize_and_finish<'a>(
    provider: &'a dyn LlmProvider,
    mut run: AgentRun,
    prompt: &'a str,
    outcomes: &'a [SubtaskOutcome],
    attachments: &'a LoadedAttachments,
    budgets: &'a RuntimeBudgets,
    routing: &'a RunRoutingContext,
    tokens_used: &'a Arc<AtomicU64>,
    deadline: Instant,
) -> Pin<Box<dyn Future<Output = laravel::Result<AgentRun>> + Send + 'a>> {
    Box::pin(async move {
        if !outcomes.iter().any(|o| o.succeeded) {
            let error_code = no_success_error_code(outcomes, deadline);
            return Box::pin(fail_run(run, error_code, tokens_used.load(Ordering::Relaxed))).await;
        }
        let findings = Findings::load(&run, outcomes).await?;
        let synthesis = Box::pin(run_synthesiser(
            provider,
            &run,
            prompt,
            &findings,
            attachments,
            budgets,
            routing,
            tokens_used,
            deadline,
        ))
        .await;
        let synthesis = match synthesis {
            Ok(text) => text,
            Err(code) => return Box::pin(fail_run(run, &code, tokens_used.load(Ordering::Relaxed))).await,
        };

        complete_run(&mut run, synthesis, outcomes, tokens_used).await?;
        Ok(run)
    })
}

/// Stores the synthesis with the citations it actually used; `partial` when any subtask failed.
async fn complete_run(
    run: &mut AgentRun,
    synthesis: String,
    outcomes: &[SubtaskOutcome],
    tokens_used: &AtomicU64,
) -> laravel::Result<()> {
    let synthesis = ensure_draft_disclaimer(synthesis, run.workflow_key.as_deref());
    let total_tokens = tokens_used.load(Ordering::Relaxed) as i64;
    let all_citations: Vec<ToolCitation> = outcomes.iter().flat_map(|o| o.citations.clone()).collect();
    let stored_citations = extract_citations(&synthesis, &all_citations);
    let citations_json = serde_json::to_string(&stored_citations).unwrap_or_else(|_| "{}".to_string());
    let any_failed = outcomes.iter().any(|o| !o.succeeded);
    let final_status = if any_failed {
        RUN_STATUS_PARTIAL
    } else {
        RUN_STATUS_COMPLETED
    };
    Box::pin(persist_run_completion(
        run,
        final_status,
        synthesis,
        citations_json,
        total_tokens,
    ))
    .await
}

fn no_success_error_code(outcomes: &[SubtaskOutcome], deadline: Instant) -> &'static str {
    let out_of_time = |outcome: &SubtaskOutcome| ["timeout", OUT_OF_TIME].contains(&outcome.text.as_str());
    if let Some(code) = shared_provider_code(outcomes) {
        code
    } else if Instant::now() >= deadline || outcomes.iter().any(out_of_time) {
        "timeout"
    } else {
        "all_subtasks_failed"
    }
}

/// The provider's error code when it is what failed every step.
fn shared_provider_code(outcomes: &[SubtaskOutcome]) -> Option<&'static str> {
    let first = outcomes.first()?;
    let (code, reason) = PROVIDER_REASONS.iter().find(|(_, reason)| *reason == first.text)?;
    outcomes.iter().all(|outcome| outcome.text == *reason).then_some(*code)
}

#[allow(clippy::too_many_arguments)]
fn prepare_plan<'a>(
    provider: &'a dyn LlmProvider,
    run: &'a mut AgentRun,
    prompt: &'a str,
    linked_case_id: Option<i64>,
    attachments: &'a LoadedAttachments,
    budgets: &'a RuntimeBudgets,
    routing: &'a mut RunRoutingContext,
    tokens_used: &'a AtomicU64,
    deadline: Instant,
) -> Pin<Box<dyn Future<Output = laravel::Result<Option<PreparedPlan>>> + Send + 'a>> {
    Box::pin(async move {
        if run.plan_approved_at.is_some() {
            return load_approved_plan(run, budgets, tokens_used).await;
        }
        let orchestrated = Box::pin(run_orchestrator(
            provider,
            run,
            prompt,
            linked_case_id,
            attachments,
            budgets,
            routing,
            tokens_used,
            deadline,
        ))
        .await;
        match orchestrated {
            Ok(plan) => persist_new_plan(run, plan, tokens_used).await,
            Err(code) => {
                mark_run_failed(run, &code, tokens_used.load(Ordering::Relaxed)).await?;
                Ok(None)
            }
        }
    })
}

/// Reuses the plan a human already approved; a missing or malformed plan fails the run.
async fn load_approved_plan(
    run: &mut AgentRun,
    budgets: &RuntimeBudgets,
    tokens_used: &AtomicU64,
) -> laravel::Result<Option<PreparedPlan>> {
    let parsed = run
        .plan_json()
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<SubtaskPlan>>(raw).ok())
        .filter(|plan| !plan.is_empty() && plan.len() <= budgets.max_subtasks);
    let Some(subtasks) = parsed else {
        mark_run_failed(run, "invalid_plan", tokens_used.load(Ordering::Relaxed)).await?;
        return Ok(None);
    };
    Ok(Some(PreparedPlan {
        subtasks,
        allow_proposals: !run.plan_auto_approved,
    }))
}

async fn record_planned_revision(run: &AgentRun, plan_json: &str, revision: i64) -> laravel::Result<()> {
    create!(AgentPlanRevision {
        firm_id: run.firm_id,
        run_id: run.id,
        user_id: run.user_id,
        revision: revision,
        action: "planned".to_string(),
        before_plan_encrypted: None::<String>,
        after_plan_encrypted: plan_json.to_string(),
        created_at: laravel::now().timestamp(),
    })
    .await?;
    Ok(())
}

/// Stores a freshly orchestrated plan: either parks the run for approval or auto-approves it
/// (read-only) and returns it for execution.
async fn persist_new_plan(
    run: &mut AgentRun,
    plan: Vec<SubtaskPlan>,
    tokens_used: &AtomicU64,
) -> laravel::Result<Option<PreparedPlan>> {
    let plan_json = serde_json::to_string(&plan).unwrap_or_else(|_| "[]".to_string());
    let auto_approved = run.workflow_key.is_none() && firm_auto_run_read_only(run.firm_id).await?;
    let total_tokens = tokens_used.load(Ordering::Relaxed) as i64;

    let stored = Box::pin(store_plan(run, plan_json, auto_approved, total_tokens)).await?;
    run.refresh().await?;
    if !stored || !auto_approved {
        return Ok(None);
    }
    Ok(Some(PreparedPlan {
        subtasks: plan,
        allow_proposals: false,
    }))
}

/// Records the plan and its revision together; `false` when the run was stopped meanwhile.
async fn store_plan(run: &AgentRun, plan_json: String, auto_approved: bool, tokens: i64) -> laravel::Result<bool> {
    let next_revision = run.plan_revision + 1;
    db::transaction(async |tx| {
        if !lock_while_running(tx, run).await? {
            return Ok(false);
        }
        record_planned_revision(run, &plan_json, next_revision).await?;
        if auto_approved {
            update!(while_running(run) {
                plan_json_encrypted: Some(plan_json),
                plan_revision: next_revision,
                plan_approved_by_id: Some(run.user_id),
                plan_approved_at: Some(laravel::now().timestamp()),
                plan_auto_approved: true,
            })
            .await?;
        } else {
            update!(while_running(run) {
                status: RUN_STATUS_AWAITING_APPROVAL.to_string(),
                plan_json_encrypted: Some(plan_json),
                plan_revision: next_revision,
                tokens_used: tokens,
            })
            .await?;
        }
        Ok(true)
    })
    .await
}

#[inline(never)]
async fn persist_run_start(run: &mut AgentRun) -> laravel::Result<bool> {
    let now = laravel::now().timestamp();
    let claimed = db::query!(
        "UPDATE agent_runs
         SET status = {RUN_STATUS_RUNNING},
             started_at = COALESCE(started_at, {now}),
             updated_at = {now}
         WHERE firm_id = {run.firm_id} AND id = {run.id} AND status = {RUN_STATUS_QUEUED}
         RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    if claimed.is_none() {
        return Ok(false);
    }
    run.status = RUN_STATUS_RUNNING.to_string();
    if run.started_at.is_none() {
        run.started_at = Some(now);
    }
    Ok(true)
}

#[inline(never)]
async fn persist_run_completion(
    run: &mut AgentRun,
    final_status: &str,
    synthesis: String,
    citations_json: String,
    tokens_used: i64,
) -> laravel::Result<()> {
    update!(while_running(run) {
        status: final_status.to_string(),
        answer_encrypted: Some(from_outside(synthesis)),
        citations_json_encrypted: Some(citations_json),
        tokens_used: tokens_used,
        finished_at: Some(laravel::now().timestamp()),
    })
    .await?;
    run.refresh().await
}

async fn mark_run_failed(run: &mut AgentRun, error_code: &str, total_tokens: u64) -> laravel::Result<()> {
    update!(while_running(run) {
        status: RUN_STATUS_FAILED.to_string(),
        error_code: Some(error_code.to_string()),
        tokens_used: total_tokens as i64,
        finished_at: Some(laravel::now().timestamp()),
    })
    .await?;
    run.refresh().await
}

async fn firm_auto_run_read_only(firm_id: i64) -> laravel::Result<bool> {
    let firm = Firm::find(firm_id).await?;
    Ok(firm
        .and_then(|f| f.public_site_identity)
        .is_some_and(|identity| identity.erp_ai_auto_run_read_only))
}

#[inline(never)]
async fn fail_run(mut run: AgentRun, error_code: &str, total_tokens: u64) -> laravel::Result<AgentRun> {
    mark_run_failed(&mut run, error_code, total_tokens).await?;
    Ok(run)
}

use super::*;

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
        if !Box::pin(persist_run_start(run)).await? {
            return Ok(None);
        }

        let attachments = match Box::pin(load_run_attachments(user, run)).await {
            Ok(loaded) => loaded,
            Err(code) => {
                mark_run_failed(run, &code, tokens_used.load(Ordering::Relaxed)).await?;
                return Ok(None);
            }
        };

        let Some(prepared) = Box::pin(prepare_plan(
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
        .await?
        else {
            return Ok(None);
        };

        let allow_proposals = prepared.allow_proposals;
        let plan = prepared.subtasks;
        let mut subtasks = Vec::with_capacity(plan.len());
        for item in &plan {
            let subtask = create!(AgentSubtask {
                firm_id: run.firm_id,
                run_id: run.id,
                agent_type: item.agent_type.as_str().to_string(),
                status: SUBTASK_STATUS_QUEUED.to_string(),
                objective_encrypted: item.objective.clone(),
                steps_used: 0,
                tokens_used: 0,
            })
            .await?;
            subtasks.push((subtask, item.clone()));
        }

        Ok(Some((attachments, subtasks, allow_proposals)))
    })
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
        let any_succeeded = outcomes.iter().any(|o| o.succeeded);
        let any_failed = outcomes.iter().any(|o| !o.succeeded);

        if !any_succeeded {
            let error_code = if Instant::now() >= deadline || outcomes.iter().any(|o| o.text == "timeout") {
                "timeout"
            } else {
                "all_subtasks_failed"
            };
            return Box::pin(fail_run(run, error_code, tokens_used.load(Ordering::Relaxed))).await;
        }

        let mut all_citations = Vec::new();
        for outcome in outcomes {
            all_citations.extend(outcome.citations.clone());
        }

        let synthesis = match Box::pin(run_synthesiser(
            provider,
            &run,
            prompt,
            outcomes,
            attachments,
            budgets,
            routing,
            tokens_used,
            deadline,
        ))
        .await
        {
            Ok(text) => text,
            Err(code) => {
                return Box::pin(fail_run(run, &code, tokens_used.load(Ordering::Relaxed))).await;
            }
        };

        let stored_citations = extract_citations(&synthesis, &all_citations);
        let citations_json = serde_json::to_string(&stored_citations).unwrap_or_else(|_| "{}".to_string());
        let final_status = if any_failed {
            RUN_STATUS_PARTIAL
        } else {
            RUN_STATUS_COMPLETED
        };

        Box::pin(persist_run_completion(
            &mut run,
            final_status,
            synthesis,
            citations_json,
            tokens_used.load(Ordering::Relaxed) as i64,
        ))
        .await?;

        Ok(run)
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn prepare_plan<'a>(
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
            let Some(raw_plan) = run.plan_json_encrypted.as_deref() else {
                mark_run_failed(run, "invalid_plan", tokens_used.load(Ordering::Relaxed)).await?;
                return Ok(None);
            };
            let Ok(parsed) = serde_json::from_str::<Vec<SubtaskPlan>>(raw_plan) else {
                mark_run_failed(run, "invalid_plan", tokens_used.load(Ordering::Relaxed)).await?;
                return Ok(None);
            };
            if parsed.is_empty() || parsed.len() > budgets.max_subtasks {
                mark_run_failed(run, "invalid_plan", tokens_used.load(Ordering::Relaxed)).await?;
                return Ok(None);
            }
            return Ok(Some(PreparedPlan {
                subtasks: parsed,
                allow_proposals: !run.plan_auto_approved,
            }));
        }

        let plan = match Box::pin(run_orchestrator(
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
        .await
        {
            Ok(plan) => plan,
            Err(code) => {
                mark_run_failed(run, &code, tokens_used.load(Ordering::Relaxed)).await?;
                return Ok(None);
            }
        };

        let plan_json = serde_json::to_string(&plan).unwrap_or_else(|_| "[]".to_string());
        let next_revision = run.plan_revision + 1;

        create!(AgentPlanRevision {
            firm_id: run.firm_id,
            run_id: run.id,
            user_id: run.user_id,
            revision: next_revision,
            action: "planned".to_string(),
            before_plan_encrypted: None::<String>,
            after_plan_encrypted: plan_json.clone(),
            created_at: laravel::now().timestamp(),
        })
        .await?;

        if !firm_auto_run_read_only(run.firm_id).await? {
            update!(run {
                status: RUN_STATUS_AWAITING_APPROVAL.to_string(),
                plan_json_encrypted: Some(plan_json),
                plan_revision: next_revision,
                tokens_used: tokens_used.load(Ordering::Relaxed) as i64,
            })
            .await?;
            return Ok(None);
        }

        let approved_at = laravel::now().timestamp();
        update!(run {
            plan_json_encrypted: Some(plan_json),
            plan_revision: next_revision,
            plan_approved_by_id: Some(run.user_id),
            plan_approved_at: Some(approved_at),
            plan_auto_approved: true,
        })
        .await?;
        Ok(Some(PreparedPlan {
            subtasks: plan,
            allow_proposals: false,
        }))
    })
}

#[inline(never)]
pub(super) async fn persist_run_start(run: &mut AgentRun) -> laravel::Result<bool> {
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
pub(super) async fn persist_run_completion(
    run: &mut AgentRun,
    final_status: &str,
    synthesis: String,
    citations_json: String,
    tokens_used: i64,
) -> laravel::Result<()> {
    update!(run {
        status: final_status.to_string(),
        answer_encrypted: Some(synthesis),
        citations_json_encrypted: Some(citations_json),
        tokens_used: tokens_used,
        finished_at: Some(laravel::now().timestamp()),
    })
    .await?;
    Ok(())
}

pub(super) async fn mark_run_failed(run: &mut AgentRun, error_code: &str, total_tokens: u64) -> laravel::Result<()> {
    update!(run {
        status: RUN_STATUS_FAILED.to_string(),
        error_code: Some(error_code.to_string()),
        tokens_used: total_tokens as i64,
        finished_at: Some(laravel::now().timestamp()),
    })
    .await?;
    Ok(())
}

pub(super) async fn firm_auto_run_read_only(firm_id: i64) -> laravel::Result<bool> {
    let firm = Firm::find(firm_id).await?;
    Ok(firm
        .and_then(|f| f.public_site_identity)
        .is_some_and(|identity| identity.erp_ai_auto_run_read_only))
}

#[inline(never)]
pub(super) async fn fail_run(mut run: AgentRun, error_code: &str, total_tokens: u64) -> laravel::Result<AgentRun> {
    update!(run {
        status: RUN_STATUS_FAILED.to_string(),
        error_code: Some(error_code.to_string()),
        tokens_used: total_tokens as i64,
        finished_at: Some(laravel::now().timestamp()),
    })
    .await?;
    Ok(run)
}

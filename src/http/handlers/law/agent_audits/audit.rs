use super::*;

pub(super) async fn find_run_in_session(firm_id: i64, session_id: i64, run_id: i64) -> laravel::Result<AgentRun> {
    AgentRun::query()
        .filter(AgentRun::id.eq(run_id) & AgentRun::session_id.eq(session_id) & AgentRun::firm_id.eq(firm_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

struct AuditBundle {
    tools: LoadedToolCalls,
    proposals: Vec<ProposalAudit>,
    plan_revisions: Vec<PlanRevisionAudit>,
    llm_calls: Vec<LlmCallAudit>,
    is_owner: bool,
    is_redacted: bool,
}

pub(super) async fn build_run_audit(
    firm_id: i64,
    user: &User,
    session_case_id: Option<i64>,
    run: &AgentRun,
    is_owner: bool,
) -> laravel::Result<RunAuditView> {
    let tools = load_tool_calls(firm_id, run.id).await?;
    let (proposals, is_redacted) = load_proposals(firm_id, user, session_case_id, run).await?;
    let bundle = AuditBundle {
        tools,
        proposals,
        plan_revisions: load_plan_revisions(firm_id, run.id).await?,
        llm_calls: load_llm_calls(firm_id, run.id).await?,
        is_owner,
        is_redacted,
    };
    Ok(assemble_run_audit(run, bundle))
}

fn assemble_run_audit(run: &AgentRun, bundle: AuditBundle) -> RunAuditView {
    let allow_prose = bundle.is_owner && !bundle.is_redacted;
    let (prompt, answer) = visible_prose(run, allow_prose);
    let (citations, has_uncited_claims, fabricated_citations) = audited_citations(
        run,
        bundle.tools.has_legacy,
        bundle.tools.valid_refs,
        bundle.is_owner,
        bundle.is_redacted,
    );
    let workflow = workflow_spec_from_opt(run.workflow_key.as_deref());
    RunAuditView {
        id: run.id,
        status: run.status.clone(),
        legal_case_id: run.legal_case_id,
        workflow_key: run.workflow_key.clone(),
        workflow_label: workflow.map(|s| s.label_pt),
        prompt_version: run.prompt_version.clone(),
        draft_disclaimer: workflow.map(|s| s.draft_disclaimer_pt),
        prompt,
        plan: plan_steps(run, allow_prose),
        plan_unreadable: run.plan_json_encrypted.is_unreadable(),
        plan_auto_approved: run.plan_auto_approved,
        plan_revisions: bundle.plan_revisions,
        proposals: bundle.proposals,
        llm_calls: bundle.llm_calls,
        tool_calls: bundle.tools.calls,
        answer,
        citations,
        has_uncited_claims,
        fabricated_citations,
        citation_verification_unavailable: bundle.tools.has_legacy || citations_unreadable(run),
        error_code: run.error_code.clone(),
        token_budget: run.token_budget,
        tokens_used: run.tokens_used,
        started_at: run.started_at.map(|t| t.to_string()),
        finished_at: run.finished_at.map(|t| t.to_string()),
        created_at: run.created_at.to_string(),
    }
}

fn citations_unreadable(run: &AgentRun) -> bool {
    run.citations_json_encrypted.is_unreadable() || run.answer_encrypted.is_unreadable()
}

/// The prompt and answer text, only for the run's owner when no linked case is inaccessible.
fn visible_prose(run: &AgentRun, allow_prose: bool) -> (Option<String>, Option<String>) {
    let prompt = allow_prose.then(|| exported(&run.prompt_encrypted, "agent_runs", run.id));
    let answer = if allow_prose {
        run.answer_encrypted.exported("agent_runs", run.id)
    } else {
        None
    };
    (prompt, answer)
}

async fn load_llm_calls(firm_id: i64, run_id: i64) -> laravel::Result<Vec<LlmCallAudit>> {
    let messages = AgentMessageRecord::query()
        .filter(
            AgentMessageRecord::firm_id.eq(firm_id)
                & AgentMessageRecord::run_id.eq(run_id)
                & AgentMessageRecord::role.ne("user"),
        )
        .order_by(AgentMessageRecord::id.asc())
        .get()
        .await?;
    Ok(messages.into_iter().map(llm_call_audit).collect())
}

fn llm_call_audit(m: AgentMessageRecord) -> LlmCallAudit {
    LlmCallAudit {
        id: m.id,
        role: m.role,
        subtask_id: m.subtask_id,
        tier: m.tier,
        requested_tier: m.requested_tier,
        routing_purpose: m.routing_purpose,
        routing_reason_code: m.routing_reason_code,
        routing_capped: m.routing_capped,
        routing_degraded: m.routing_degraded,
        routing_escalated: m.routing_escalated,
        fallback_used: m.fallback_used,
        provider: m.provider,
        model: m.model,
        finish_reason: m.finish_reason,
        input_tokens: m.input_tokens,
        output_tokens: m.output_tokens,
        thought_tokens: m.thought_tokens,
        total_tokens: m.total_tokens,
        latency_ms: m.latency_ms,
        request_id: m.request_id,
        created_at: m.created_at.to_string(),
    }
}

struct LoadedToolCalls {
    calls: Vec<ToolCallAudit>,
    has_legacy: bool,
    valid_refs: HashSet<String>,
}

async fn load_proposals(
    firm_id: i64,
    user: &User,
    session_case_id: Option<i64>,
    run: &AgentRun,
) -> laravel::Result<(Vec<ProposalAudit>, bool)> {
    let raw_proposals = AgentProposal::query()
        .filter(AgentProposal::firm_id.eq(firm_id) & AgentProposal::run_id.eq(run.id))
        .order_by(AgentProposal::id.asc())
        .get()
        .await?;
    let proposal_case_ids: Vec<i64> = raw_proposals.iter().filter_map(|p| p.legal_case_id).collect();
    let is_redacted = run_has_inaccessible_case(
        user,
        firm_id,
        session_case_id,
        run.legal_case_id,
        run.id,
        &proposal_case_ids,
    )
    .await?;
    Ok((raw_proposals.into_iter().map(proposal_audit).collect(), is_redacted))
}

async fn load_tool_calls(firm_id: i64, run_id: i64) -> laravel::Result<LoadedToolCalls> {
    let raw_tool_calls = AgentToolCall::query()
        .filter(AgentToolCall::firm_id.eq(firm_id) & AgentToolCall::run_id.eq(run_id))
        .order_by(AgentToolCall::id.asc())
        .get()
        .await?;
    let mut cases_by_tool_call = load_cases_by_tool_call(firm_id, run_id).await?;
    let mut loaded = LoadedToolCalls {
        calls: Vec::new(),
        has_legacy: false,
        valid_refs: HashSet::new(),
    };
    for tc in raw_tool_calls {
        let cited_refs: Vec<String> = match tc.cited_refs_json.as_deref() {
            Some(raw) => serde_json::from_str(raw).unwrap_or_default(),
            None => {
                loaded.has_legacy = true;
                Vec::new()
            }
        };
        loaded.valid_refs.extend(cited_refs.iter().cloned());
        let touched_case_ids = cases_by_tool_call.remove(&tc.id).unwrap_or_default();
        loaded.calls.push(tool_call_audit(tc, cited_refs, touched_case_ids));
    }
    Ok(loaded)
}

async fn load_cases_by_tool_call(firm_id: i64, run_id: i64) -> laravel::Result<HashMap<i64, Vec<i64>>> {
    let case_links = AgentToolCallCase::query()
        .filter(AgentToolCallCase::firm_id.eq(firm_id) & AgentToolCallCase::run_id.eq(run_id))
        .order_by(AgentToolCallCase::legal_case_id.asc())
        .get()
        .await?;
    let mut cases_by_tool_call: HashMap<i64, Vec<i64>> = HashMap::new();
    for link in case_links {
        cases_by_tool_call
            .entry(link.tool_call_id)
            .or_default()
            .push(link.legal_case_id);
    }
    Ok(cases_by_tool_call)
}

fn tool_call_audit(tc: AgentToolCall, cited_refs: Vec<String>, touched_case_ids: Vec<i64>) -> ToolCallAudit {
    ToolCallAudit {
        id: tc.id,
        subtask_id: tc.subtask_id,
        tool_name: tc.tool_name,
        argument_ids: serde_json::from_str(&tc.argument_ids_json).unwrap_or_else(|_| json!({})),
        cited_refs,
        touched_case_ids,
        outcome: tc.outcome,
        created_at: tc.created_at.to_string(),
    }
}

fn plan_steps(run: &AgentRun, allow_prose: bool) -> Vec<PlanStepAudit> {
    run.plan_json()
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<crate::services::agent_runtime::SubtaskPlan>>(raw).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|step| PlanStepAudit {
            agent_type: step.agent_type.as_str().to_string(),
            agent_label: step.agent_type.label_pt().to_string(),
            objective: allow_prose.then_some(step.objective),
        })
        .collect()
}

async fn load_plan_revisions(firm_id: i64, run_id: i64) -> laravel::Result<Vec<PlanRevisionAudit>> {
    let revisions = AgentPlanRevision::query()
        .filter(AgentPlanRevision::firm_id.eq(firm_id) & AgentPlanRevision::run_id.eq(run_id))
        .order_by(AgentPlanRevision::revision.asc())
        .get()
        .await?;
    Ok(revisions
        .into_iter()
        .map(|rev| PlanRevisionAudit {
            id: rev.id,
            revision: rev.revision,
            action: rev.action,
            user_id: rev.user_id,
            created_at: rev.created_at.to_string(),
        })
        .collect())
}

fn proposal_audit(prop: AgentProposal) -> ProposalAudit {
    ProposalAudit {
        id: prop.id,
        subtask_id: prop.subtask_id,
        agent_type: prop.agent_type,
        kind: prop.kind,
        status: prop.status,
        legal_case_id: prop.legal_case_id,
        decided_by_id: prop.decided_by_id,
        decided_at: prop.decided_at.map(|t| t.to_string()),
        executed_record_type: prop.executed_record_type,
        executed_record_id: prop.executed_record_id,
        created_at: prop.created_at.to_string(),
    }
}

/// Returns the citations shown to the viewer, the uncited-claims flag and the fabricated refs.
fn audited_citations(
    run: &AgentRun,
    has_legacy_tool_calls: bool,
    valid_refs_set: HashSet<String>,
    is_owner: bool,
    is_redacted: bool,
) -> (Vec<ToolCitation>, bool, Vec<String>) {
    let mut citations_data: StoredCitations = run
        .citations_json()
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default();
    let fabricated = if has_legacy_tool_calls {
        let mut stored = std::mem::take(&mut citations_data.fabricated_citations);
        stored.sort();
        stored.dedup();
        stored
    } else {
        verify_citations(run, &mut citations_data, valid_refs_set)
    };

    if is_redacted {
        return (Vec::new(), false, Vec::new());
    }
    let citations = if is_owner {
        citations_data.citations
    } else {
        citations_data
            .citations
            .into_iter()
            .map(|mut c| {
                c.label = c.ref_key.clone();
                c
            })
            .collect()
    };
    (citations, citations_data.has_uncited_claims, fabricated)
}

/// Drops citations that no tool call produced and returns every fabricated ref, sorted.
fn verify_citations(run: &AgentRun, citations_data: &mut StoredCitations, valid_refs: HashSet<String>) -> Vec<String> {
    let mut fabricated_set: HashSet<String> = std::mem::take(&mut citations_data.fabricated_citations)
        .into_iter()
        .collect();
    if let Ok(Some(answer)) = run.answer() {
        let refs: Vec<String> = valid_refs.iter().cloned().collect();
        fabricated_set.extend(find_fabricated_citations(answer, &refs));
    }
    citations_data.citations.retain(|c| {
        let keep = valid_refs.contains(&c.ref_key);
        if !keep {
            fabricated_set.insert(c.ref_key.clone());
        }
        keep
    });
    let mut fabricated: Vec<String> = fabricated_set.into_iter().collect();
    fabricated.sort();
    fabricated
}

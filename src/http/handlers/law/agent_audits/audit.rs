use super::*;

pub(super) async fn find_run_in_session(firm_id: i64, session_id: i64, run_id: i64) -> laravel::Result<AgentRun> {
    AgentRun::query()
        .filter(AgentRun::id.eq(run_id) & AgentRun::session_id.eq(session_id) & AgentRun::firm_id.eq(firm_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

pub(super) async fn build_run_audit(
    firm_id: i64,
    user: &User,
    session_case_id: Option<i64>,
    run: &AgentRun,
    is_owner: bool,
    case_access_cache: &mut HashMap<i64, bool>,
) -> laravel::Result<RunAuditView> {
    let messages = AgentMessageRecord::query()
        .filter(
            AgentMessageRecord::firm_id.eq(firm_id)
                & AgentMessageRecord::run_id.eq(run.id)
                & AgentMessageRecord::role.ne("user"),
        )
        .order_by(AgentMessageRecord::id.asc())
        .get()
        .await?;

    let llm_calls = messages
        .into_iter()
        .map(|m| LlmCallAudit {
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
        })
        .collect();

    let raw_tool_calls = AgentToolCall::query()
        .filter(AgentToolCall::firm_id.eq(firm_id) & AgentToolCall::run_id.eq(run.id))
        .order_by(AgentToolCall::id.asc())
        .get()
        .await?;

    let case_links = AgentToolCallCase::query()
        .filter(AgentToolCallCase::firm_id.eq(firm_id) & AgentToolCallCase::run_id.eq(run.id))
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

    let mut has_legacy_tool_calls = false;
    let mut valid_refs_set: HashSet<String> = HashSet::new();
    let tool_calls: Vec<ToolCallAudit> = raw_tool_calls
        .into_iter()
        .map(|tc| {
            let argument_ids = serde_json::from_str(&tc.argument_ids_json).unwrap_or_else(|_| json!({}));
            let cited_refs: Vec<String> = match tc.cited_refs_json.as_deref() {
                Some(raw) => serde_json::from_str(raw).unwrap_or_default(),
                None => {
                    has_legacy_tool_calls = true;
                    Vec::new()
                }
            };
            for r in &cited_refs {
                valid_refs_set.insert(r.clone());
            }
            let touched_case_ids = cases_by_tool_call.remove(&tc.id).unwrap_or_default();
            ToolCallAudit {
                id: tc.id,
                subtask_id: tc.subtask_id,
                tool_name: tc.tool_name,
                argument_ids,
                cited_refs,
                touched_case_ids,
                outcome: tc.outcome,
                created_at: tc.created_at.to_string(),
            }
        })
        .collect();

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
        case_access_cache,
    )
    .await?;
    let allow_prose = is_owner && !is_redacted;

    let plan: Vec<PlanStepAudit> = run
        .plan_json_encrypted
        .as_deref()
        .and_then(|raw| serde_json::from_str::<Vec<crate::services::agent_runtime::SubtaskPlan>>(raw).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|step| PlanStepAudit {
            agent_type: step.agent_type.as_str().to_string(),
            agent_label: step.agent_type.label_pt().to_string(),
            objective: if allow_prose { Some(step.objective) } else { None },
        })
        .collect();

    let plan_revisions: Vec<PlanRevisionAudit> = AgentPlanRevision::query()
        .filter(AgentPlanRevision::firm_id.eq(firm_id) & AgentPlanRevision::run_id.eq(run.id))
        .order_by(AgentPlanRevision::revision.asc())
        .get()
        .await?
        .into_iter()
        .map(|rev| PlanRevisionAudit {
            id: rev.id,
            revision: rev.revision,
            action: rev.action,
            user_id: rev.user_id,
            created_at: rev.created_at.to_string(),
        })
        .collect();

    let proposals: Vec<ProposalAudit> = raw_proposals
        .into_iter()
        .map(|prop| ProposalAudit {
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
        })
        .collect();

    let mut citations_data: StoredCitations = run
        .citations_json_encrypted
        .as_deref()
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default();

    let mut fabricated_citations = if has_legacy_tool_calls {
        let mut stored_fabricated = citations_data.fabricated_citations;
        stored_fabricated.sort();
        stored_fabricated.dedup();
        stored_fabricated
    } else {
        let valid_refs: Vec<String> = valid_refs_set.into_iter().collect();
        let mut fabricated_set: HashSet<String> = citations_data.fabricated_citations.into_iter().collect();
        if let Some(answer) = run.answer_encrypted.as_deref() {
            for f in find_fabricated_citations(answer, &valid_refs) {
                fabricated_set.insert(f);
            }
        }
        citations_data.citations.retain(|c| {
            if valid_refs.iter().any(|r| r == &c.ref_key) {
                true
            } else {
                fabricated_set.insert(c.ref_key.clone());
                false
            }
        });
        let mut fabricated: Vec<String> = fabricated_set.into_iter().collect();
        fabricated.sort();
        fabricated
    };

    let (citations, has_uncited_claims, fabricated_citations) = if is_redacted {
        fabricated_citations.clear();
        (Vec::new(), false, fabricated_citations)
    } else if !is_owner {
        let redacted_citations = citations_data
            .citations
            .into_iter()
            .map(|mut c| {
                c.label = c.ref_key.clone();
                c
            })
            .collect();
        (
            redacted_citations,
            citations_data.has_uncited_claims,
            fabricated_citations,
        )
    } else {
        (
            citations_data.citations,
            citations_data.has_uncited_claims,
            fabricated_citations,
        )
    };

    Ok(RunAuditView {
        id: run.id,
        status: run.status.clone(),
        legal_case_id: run.legal_case_id,
        prompt: if allow_prose {
            Some(run.prompt_encrypted.as_str().to_string())
        } else {
            None
        },
        plan,
        plan_auto_approved: run.plan_auto_approved,
        plan_revisions,
        proposals,
        llm_calls,
        tool_calls,
        answer: if allow_prose {
            run.answer_encrypted.as_deref().map(|s| s.to_string())
        } else {
            None
        },
        citations,
        has_uncited_claims,
        fabricated_citations,
        citation_verification_unavailable: has_legacy_tool_calls,
        error_code: run.error_code.clone(),
        token_budget: run.token_budget,
        tokens_used: run.tokens_used,
        started_at: run.started_at.map(|t| t.to_string()),
        finished_at: run.finished_at.map(|t| t.to_string()),
        created_at: run.created_at.to_string(),
    })
}

//! Audit trail viewer and JSON/CSV exports for ERP AI agent runs (#54, ADR 0051).

use std::collections::{HashMap, HashSet};

use laravel::auth::Authenticated;
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::agent_runtime::{AUDIT_AGENTS_PERMISSION, USE_AGENTS_PERMISSION};
use crate::models::{
    AgentMessageRecord, AgentPlanRevision, AgentProposal, AgentRun, AgentSession, AgentToolCall, AgentToolCallCase,
    FirmUser, User, record_activity,
};
use crate::services::agent_runtime::{
    CaseAccess, StoredCitations, ToolCitation, find_fabricated_citations, resolve_case, run_has_inaccessible_case,
};
use crate::services::timesheets::csv_cell;

#[derive(Serialize)]
struct PlanStepAudit {
    agent_type: String,
    agent_label: String,
    objective: Option<String>,
}

#[derive(Serialize)]
struct PlanRevisionAudit {
    id: i64,
    revision: i64,
    action: String,
    user_id: i64,
    created_at: String,
}

#[derive(Serialize)]
struct ProposalAudit {
    id: i64,
    subtask_id: i64,
    agent_type: String,
    kind: String,
    status: String,
    legal_case_id: Option<i64>,
    decided_by_id: Option<i64>,
    decided_at: Option<String>,
    executed_record_type: Option<String>,
    executed_record_id: Option<i64>,
    created_at: String,
}

#[derive(Serialize)]
struct LlmCallAudit {
    id: i64,
    role: String,
    subtask_id: Option<i64>,
    tier: Option<String>,
    requested_tier: Option<String>,
    routing_purpose: Option<String>,
    routing_reason_code: Option<String>,
    routing_capped: bool,
    routing_degraded: bool,
    routing_escalated: bool,
    fallback_used: bool,
    provider: Option<String>,
    model: Option<String>,
    finish_reason: Option<String>,
    input_tokens: Option<i64>,
    output_tokens: Option<i64>,
    thought_tokens: Option<i64>,
    total_tokens: Option<i64>,
    latency_ms: Option<i64>,
    request_id: Option<String>,
    created_at: String,
}

#[derive(Serialize)]
struct ToolCallAudit {
    id: i64,
    subtask_id: i64,
    tool_name: String,
    argument_ids: Value,
    cited_refs: Vec<String>,
    touched_case_ids: Vec<i64>,
    outcome: String,
    created_at: String,
}

#[derive(Serialize)]
struct RunAuditView {
    id: i64,
    status: String,
    legal_case_id: Option<i64>,
    prompt: Option<String>,
    plan: Vec<PlanStepAudit>,
    plan_auto_approved: bool,
    plan_revisions: Vec<PlanRevisionAudit>,
    proposals: Vec<ProposalAudit>,
    llm_calls: Vec<LlmCallAudit>,
    tool_calls: Vec<ToolCallAudit>,
    answer: Option<String>,
    citations: Vec<ToolCitation>,
    has_uncited_claims: bool,
    fabricated_citations: Vec<String>,
    citation_verification_unavailable: bool,
    error_code: Option<String>,
    token_budget: i64,
    tokens_used: i64,
    started_at: Option<String>,
    finished_at: Option<String>,
    created_at: String,
}

#[derive(Serialize)]
struct RunAuditJsonExport {
    firm_id: i64,
    session_id: i64,
    run_id: i64,
    legal_case_id: Option<i64>,
    status: String,
    error_code: Option<String>,
    token_budget: i64,
    tokens_used: i64,
    started_at: Option<String>,
    finished_at: Option<String>,
    created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    prompt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    answer: Option<String>,
    citation_refs: Vec<String>,
    has_uncited_claims: bool,
    fabricated_citations: Vec<String>,
    citation_verification_unavailable: bool,
    plan_auto_approved: bool,
    plan_revisions: Vec<PlanRevisionAudit>,
    proposals: Vec<ProposalAudit>,
    llm_calls: Vec<LlmCallAudit>,
    tool_calls: Vec<ToolCallAudit>,
}

pub async fn show(Authenticated(user): Authenticated<User>, Params(session_id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (session, is_owner) = authorize_audit(&user, ctx.firm.id, session_id).await?;

    if !is_owner {
        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "agent_session.audit_viewed",
            Some("agent_session"),
            Some(session.id),
            json!({
                "session_id": session.id,
                "session_user_id": session.user_id,
            }),
        )
        .await?;
    }

    let runs = AgentRun::query()
        .filter(AgentRun::firm_id.eq(ctx.firm.id) & AgentRun::session_id.eq(session.id))
        .order_by(AgentRun::id.desc())
        .limit(20)
        .get()
        .await?;

    let mut case_access_cache: HashMap<i64, bool> = HashMap::new();
    let mut run_views = Vec::with_capacity(runs.len());
    for run in &runs {
        run_views.push(
            build_run_audit(
                ctx.firm.id,
                &user,
                session.legal_case_id,
                run,
                is_owner,
                &mut case_access_cache,
            )
            .await?,
        );
    }

    let session_case_accessible = match session.legal_case_id {
        Some(cid) => matches!(resolve_case(&user, ctx.firm.id, cid).await?, CaseAccess::Open(_)),
        None => true,
    };

    Ok(inertia::render(
        "Erp/Law/AssistenteAudit",
        props! {
            firm_name => ctx.firm.name,
            is_owner => is_owner,
            session => json!({
                "id": session.id,
                "title": if is_owner && session_case_accessible { Some(session.title_encrypted.as_str()) } else { None },
                "legal_case_id": session.legal_case_id,
                "user_id": session.user_id,
                "created_at": session.created_at.to_string(),
            }),
            runs => run_views,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn export_json(
    Authenticated(user): Authenticated<User>,
    Params((session_id, run_id)): Params<(i64, i64)>,
) -> laravel::Result<Download> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (session, is_owner) = authorize_audit(&user, ctx.firm.id, session_id).await?;
    if is_owner {
        crate::services::export_guard::check_rate_limit_only(ctx.firm.id, user.id).await?;
    } else {
        crate::services::export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;
    }
    let run = find_run_in_session(ctx.firm.id, session.id, run_id).await?;

    if !is_owner {
        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "agent_run.audit_exported",
            Some("agent_run"),
            Some(run.id),
            json!({
                "session_id": session.id,
                "session_user_id": session.user_id,
                "run_id": run.id,
                "format": "json",
            }),
        )
        .await?;
    }

    let mut case_access_cache: HashMap<i64, bool> = HashMap::new();
    let view = build_run_audit(
        ctx.firm.id,
        &user,
        session.legal_case_id,
        &run,
        is_owner,
        &mut case_access_cache,
    )
    .await?;
    let export = RunAuditJsonExport {
        firm_id: ctx.firm.id,
        session_id: session.id,
        run_id: run.id,
        legal_case_id: run.legal_case_id,
        status: view.status,
        error_code: view.error_code,
        token_budget: view.token_budget,
        tokens_used: view.tokens_used,
        started_at: view.started_at,
        finished_at: view.finished_at,
        created_at: view.created_at,
        prompt: view.prompt,
        answer: view.answer,
        citation_refs: view.citations.into_iter().map(|c| c.ref_key).collect(),
        has_uncited_claims: view.has_uncited_claims,
        fabricated_citations: view.fabricated_citations,
        citation_verification_unavailable: view.citation_verification_unavailable,
        plan_auto_approved: view.plan_auto_approved,
        plan_revisions: view.plan_revisions,
        proposals: view.proposals,
        llm_calls: view.llm_calls,
        tool_calls: view.tool_calls,
    };

    let body = serde_json::to_vec_pretty(&export).unwrap_or_else(|_| b"{}".to_vec());
    crate::services::export_guard::record_export(ctx.firm.id, user.id, "agent_audit_json", 1).await?;
    Ok(Download::new(format!("auditoria-execucao-{run_id}.json"), body)
        .content_type("application/json; charset=utf-8")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ]))
}

pub async fn export_csv(
    Authenticated(user): Authenticated<User>,
    Params((session_id, run_id)): Params<(i64, i64)>,
) -> laravel::Result<Download> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (session, is_owner) = authorize_audit(&user, ctx.firm.id, session_id).await?;
    if is_owner {
        crate::services::export_guard::check_rate_limit_only(ctx.firm.id, user.id).await?;
    } else {
        crate::services::export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;
    }
    let run = find_run_in_session(ctx.firm.id, session.id, run_id).await?;

    if !is_owner {
        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "agent_run.audit_exported",
            Some("agent_run"),
            Some(run.id),
            json!({
                "session_id": session.id,
                "session_user_id": session.user_id,
                "run_id": run.id,
                "format": "csv",
            }),
        )
        .await?;
    }

    let mut case_access_cache: HashMap<i64, bool> = HashMap::new();
    let view = build_run_audit(
        ctx.firm.id,
        &user,
        session.legal_case_id,
        &run,
        is_owner,
        &mut case_access_cache,
    )
    .await?;
    let mut csv = vec![
        "tipo_evento,id,run_id,subtask_id,papel_ou_ferramenta,tier,requested_tier,routing_purpose,routing_reason_code,routing_capped,routing_degraded,routing_escalated,fallback_used,provider,model,finish_reason,tokens_total,latency_ms,request_id,argument_ids,cited_refs,touched_case_ids,outcome,fabricated_citations,plan_auto_approved,decided_by_id,executed_record,created_at"
            .to_string(),
    ];

    for call in &view.llm_calls {
        csv.push(csv_row(&[
            "llm_call",
            &call.id.to_string(),
            &view.id.to_string(),
            &call.subtask_id.map(|v| v.to_string()).unwrap_or_default(),
            &call.role,
            call.tier.as_deref().unwrap_or(""),
            call.requested_tier.as_deref().unwrap_or(""),
            call.routing_purpose.as_deref().unwrap_or(""),
            call.routing_reason_code.as_deref().unwrap_or(""),
            if call.routing_capped { "true" } else { "false" },
            if call.routing_degraded { "true" } else { "false" },
            if call.routing_escalated { "true" } else { "false" },
            if call.fallback_used { "true" } else { "false" },
            call.provider.as_deref().unwrap_or(""),
            call.model.as_deref().unwrap_or(""),
            call.finish_reason.as_deref().unwrap_or(""),
            &call.total_tokens.map(|v| v.to_string()).unwrap_or_default(),
            &call.latency_ms.map(|v| v.to_string()).unwrap_or_default(),
            call.request_id.as_deref().unwrap_or(""),
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            &call.created_at,
        ]));
    }

    for tc in &view.tool_calls {
        let args_str = tc.argument_ids.to_string();
        let refs_str = tc.cited_refs.join(";");
        let cases_str = tc
            .touched_case_ids
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(";");
        csv.push(csv_row(&[
            "tool_call",
            &tc.id.to_string(),
            &view.id.to_string(),
            &tc.subtask_id.to_string(),
            &tc.tool_name,
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            &args_str,
            &refs_str,
            &cases_str,
            &tc.outcome,
            "",
            "",
            "",
            "",
            &tc.created_at,
        ]));
    }

    for rev in &view.plan_revisions {
        csv.push(csv_row(&[
            "plan_revision",
            &rev.id.to_string(),
            &view.id.to_string(),
            "",
            &format!("rev_{}", rev.revision),
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            &rev.action,
            "",
            if view.plan_auto_approved { "true" } else { "false" },
            &rev.user_id.to_string(),
            "",
            &rev.created_at,
        ]));
    }

    for prop in &view.proposals {
        let executed_record = match (&prop.executed_record_type, prop.executed_record_id) {
            (Some(t), Some(id)) => format!("{t}:{id}"),
            _ => String::new(),
        };
        csv.push(csv_row(&[
            "proposal",
            &prop.id.to_string(),
            &view.id.to_string(),
            &prop.subtask_id.to_string(),
            &prop.kind,
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            &prop.legal_case_id.map(|v| v.to_string()).unwrap_or_default(),
            &prop.status,
            "",
            "",
            &prop.decided_by_id.map(|v| v.to_string()).unwrap_or_default(),
            &executed_record,
            &prop.created_at,
        ]));
    }

    let citation_refs = view
        .citations
        .iter()
        .map(|c| c.ref_key.as_str())
        .collect::<Vec<_>>()
        .join(";");
    let fabricated_refs = view.fabricated_citations.join(";");
    csv.push(csv_row(&[
        "run_summary",
        &view.id.to_string(),
        &view.id.to_string(),
        "",
        "synthesis",
        "",
        "",
        "",
        "",
        "",
        "",
        "",
        "",
        "",
        "",
        "",
        &view.tokens_used.to_string(),
        "",
        "",
        "",
        &citation_refs,
        &view.legal_case_id.map(|v| v.to_string()).unwrap_or_default(),
        &view.status,
        &fabricated_refs,
        if view.plan_auto_approved { "true" } else { "false" },
        "",
        "",
        &view.created_at,
    ]));

    let row_count = csv.len().saturating_sub(1);
    crate::services::export_guard::record_export(ctx.firm.id, user.id, "agent_audit_csv", row_count).await?;
    let body = (csv.join("\r\n") + "\r\n").into_bytes();
    Ok(Download::new(format!("auditoria-execucao-{run_id}.csv"), body)
        .content_type("text/csv; charset=utf-8")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ]))
}

async fn authorize_audit(user: &User, firm_id: i64, session_id: i64) -> laravel::Result<(AgentSession, bool)> {
    let session = AgentSession::find_in_firm(firm_id, session_id).await?;
    let is_owner = session.user_id == user.id;
    let has_audit = FirmUser::user_has_permission(user.id, firm_id, AUDIT_AGENTS_PERMISSION)
        .await
        .unwrap_or(false);
    let has_use = FirmUser::user_has_permission(user.id, firm_id, USE_AGENTS_PERMISSION)
        .await
        .unwrap_or(false);

    if !is_owner && !has_audit {
        return Err(laravel::abort(404));
    }
    if is_owner && !has_use && !has_audit {
        return Err(laravel::abort(403));
    }

    Ok((session, is_owner))
}

async fn find_run_in_session(firm_id: i64, session_id: i64, run_id: i64) -> laravel::Result<AgentRun> {
    AgentRun::query()
        .filter(AgentRun::id.eq(run_id) & AgentRun::session_id.eq(session_id) & AgentRun::firm_id.eq(firm_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn build_run_audit(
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

fn csv_row(cells: &[&str]) -> String {
    cells.iter().map(|c| csv_cell(c)).collect::<Vec<_>>().join(",")
}

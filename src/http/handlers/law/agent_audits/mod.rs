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
use crate::services::agent_run_access::run_has_inaccessible_case;
use crate::services::agent_runtime::{
    CaseAccess, StoredCitations, ToolCitation, find_fabricated_citations, resolve_case, workflow_spec_from_opt,
};
use crate::services::timesheets::csv_cell;
use crate::support::lenient_encrypted::{exported, shown};

mod audit;
mod csv;

use audit::*;
pub use csv::*;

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
    workflow_key: Option<String>,
    workflow_label: Option<&'static str>,
    prompt_version: Option<String>,
    draft_disclaimer: Option<&'static str>,
    prompt: Option<String>,
    plan: Vec<PlanStepAudit>,
    /// The stored plan cannot be opened, so `plan` is empty although there was one (#519).
    plan_unreadable: bool,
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
    workflow_key: Option<String>,
    workflow_label: Option<&'static str>,
    prompt_version: Option<String>,
    draft_disclaimer: Option<&'static str>,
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
        record_session_view(&user, ctx.firm.id, &session).await?;
    }
    let run_views = session_run_views(&user, ctx.firm.id, &session, is_owner).await?;

    let session_case_accessible = match session.legal_case_id {
        Some(cid) => matches!(resolve_case(&user, ctx.firm.id, cid).await?, CaseAccess::Open(_)),
        None => true,
    };
    let title =
        (is_owner && session_case_accessible).then_some(shown(&session.title_encrypted, "agent_sessions", session.id));

    Ok(inertia::render(
        "Erp/Law/AssistenteAudit",
        props! {
            firm_name => ctx.firm.name,
            is_owner => is_owner,
            session => json!({
                "id": session.id,
                "title": title,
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

async fn record_session_view(user: &User, firm_id: i64, session: &AgentSession) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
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
    Ok(())
}

async fn session_run_views(
    user: &User,
    firm_id: i64,
    session: &AgentSession,
    is_owner: bool,
) -> laravel::Result<Vec<RunAuditView>> {
    let runs = AgentRun::query()
        .filter(AgentRun::firm_id.eq(firm_id) & AgentRun::session_id.eq(session.id))
        .order_by(AgentRun::id.desc())
        .limit(20)
        .get()
        .await?;
    let mut run_views = Vec::with_capacity(runs.len());
    for run in &runs {
        run_views.push(build_run_audit(firm_id, user, session.legal_case_id, run, is_owner).await?);
    }
    Ok(run_views)
}

/// The authorized, rate-limited and audit-logged state shared by the CSV and JSON exports.
struct PreparedExport {
    firm_id: i64,
    session_id: i64,
    run: AgentRun,
    view: RunAuditView,
}

async fn prepare_export(user: &User, session_id: i64, run_id: i64, format: &str) -> laravel::Result<PreparedExport> {
    let ctx = FirmContext::resolve_for_user(user).await?;
    let (session, is_owner) = authorize_audit(user, ctx.firm.id, session_id).await?;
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
                "format": format,
            }),
        )
        .await?;
    }

    let view = build_run_audit(ctx.firm.id, user, session.legal_case_id, &run, is_owner).await?;
    Ok(PreparedExport {
        firm_id: ctx.firm.id,
        session_id: session.id,
        run,
        view,
    })
}

fn export_download(filename: String, content_type: &str, body: Vec<u8>) -> Download {
    Download::new(filename, body).content_type(content_type).with_headers([
        ("cache-control", "private, no-store"),
        ("x-content-type-options", "nosniff"),
    ])
}

fn build_json_export(
    firm_id: i64,
    session_id: i64,
    run_id: i64,
    legal_case_id: Option<i64>,
    view: RunAuditView,
) -> Vec<u8> {
    let export = RunAuditJsonExport {
        firm_id,
        session_id,
        run_id,
        legal_case_id,
        workflow_key: view.workflow_key,
        workflow_label: view.workflow_label,
        prompt_version: view.prompt_version,
        draft_disclaimer: view.draft_disclaimer,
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
    serde_json::to_vec_pretty(&export).unwrap_or_else(|_| b"{}".to_vec())
}

pub async fn export_json(
    Authenticated(user): Authenticated<User>,
    Params((session_id, run_id)): Params<(i64, i64)>,
) -> laravel::Result<Download> {
    let prepared = prepare_export(&user, session_id, run_id, "json").await?;
    let firm_id = prepared.firm_id;
    let body = build_json_export(
        firm_id,
        prepared.session_id,
        prepared.run.id,
        prepared.run.legal_case_id,
        prepared.view,
    );
    crate::services::export_guard::record_export(firm_id, user.id, "agent_audit_json", 1).await?;
    Ok(export_download(
        format!("auditoria-execucao-{run_id}.json"),
        "application/json; charset=utf-8",
        body,
    ))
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

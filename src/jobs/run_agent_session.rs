//! Background job for executing an ERP agent runtime run (#52, ADR 0048).

use laravel::config::Section;
use laravel::model::update;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};

use crate::config::services::{Gemini, LegalWorkflows};
use crate::models::agent_runtime::{RUN_STATUS_AWAITING_APPROVAL, RUN_STATUS_FAILED};
use crate::models::{AgentRun, Firm, FirmUser, User};
use crate::services::agent_runtime::{RuntimeLlmOverride, effective_erp_ai_enabled, execute_run_with_connector};
use crate::services::agents::gemini::GeminiTransport;
use crate::services::connectors::ConnectorTransport;
use crate::services::pii_redaction::factory;

#[derive(Queueable)]
pub struct RunAgentSession {
    pub firm_id: i64,
    pub user_id: i64,
    pub run_id: i64,
}

#[job(name = "agent_runtime.run", tries = 1, timeout = 2.minutes())]
impl RunAgentSession {
    pub async fn handle(
        self,
        gemini: Section<Gemini>,
        legal_workflows: Section<LegalWorkflows>,
        transport: Inject<dyn GeminiTransport>,
        connector_transport: Inject<dyn ConnectorTransport>,
        override_provider: Inject<RuntimeLlmOverride>,
    ) -> laravel::Result<()> {
        handle_inner(
            self,
            gemini,
            legal_workflows.enabled,
            transport,
            connector_transport,
            override_provider,
        )
        .await
    }
}

#[inline(never)]
fn handle_inner(
    job: RunAgentSession,
    gemini: Section<Gemini>,
    legal_workflows_enabled: bool,
    transport: Inject<dyn GeminiTransport>,
    connector_transport: Inject<dyn ConnectorTransport>,
    override_provider: Inject<RuntimeLlmOverride>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = laravel::Result<()>> + Send>> {
    Box::pin(run_session(
        job,
        gemini,
        legal_workflows_enabled,
        transport,
        connector_transport,
        override_provider,
    ))
}

async fn run_session(
    job: RunAgentSession,
    gemini: Section<Gemini>,
    legal_workflows_enabled: bool,
    transport: Inject<dyn GeminiTransport>,
    connector_transport: Inject<dyn ConnectorTransport>,
    override_provider: Inject<RuntimeLlmOverride>,
) -> laravel::Result<()> {
    let Some((firm, user, mut run)) = load_session(&job).await? else {
        return Ok(());
    };
    if run.workflow_key.is_some() && !legal_workflows_enabled {
        return fail_run_with_code(&mut run, "workflow_disabled").await;
    }
    if !effective_erp_ai_enabled(&gemini, Some(&firm)) {
        return fail_run_with_code(&mut run, "ai_disabled").await;
    }

    let Some(provider) = factory::resolve(override_provider.0.as_ref(), &gemini, transport.into()) else {
        return fail_run_with_code(&mut run, "ai_disabled").await;
    };
    if let Err(err) = Box::pin(execute_run_with_connector(
        provider.as_ref(),
        &user,
        run,
        connector_transport.into(),
    ))
    .await
    {
        mark_run_failed_if_active(job.firm_id, job.run_id, "runtime_error").await;
        return Err(err);
    }
    Ok(())
}

/// The firm, user and run a session may execute; `None` when any is gone or the member's access was revoked.
async fn load_session(job: &RunAgentSession) -> laravel::Result<Option<(Firm, User, AgentRun)>> {
    let Some(firm) = Firm::find(job.firm_id).await? else {
        return Ok(None);
    };
    let Some(user) = User::find(job.user_id).await? else {
        return Ok(None);
    };
    if !Box::pin(ensure_member_active_for_run(&user, firm.id, job.run_id)).await? {
        return Ok(None);
    }
    let Some(run) = AgentRun::query()
        .filter(AgentRun::id.eq(job.run_id) & AgentRun::firm_id.eq(job.firm_id) & AgentRun::user_id.eq(job.user_id))
        .first()
        .await?
    else {
        return Ok(None);
    };
    Ok(Some((firm, user, run)))
}

async fn fail_run_with_code(run: &mut AgentRun, error_code: &str) -> laravel::Result<()> {
    update!(run {
        status: RUN_STATUS_FAILED.to_string(),
        error_code: Some(error_code.to_string()),
        finished_at: Some(laravel::now().timestamp()),
    })
    .await?;
    Ok(())
}

async fn ensure_member_active_for_run(user: &User, firm_id: i64, run_id: i64) -> laravel::Result<bool> {
    if user.deleted_at.is_none() && FirmUser::active_in_firm(user.id, firm_id).await?.is_some() {
        return Ok(true);
    }
    let now = laravel::now().timestamp();
    let _ = laravel::db::query!(
        "UPDATE agent_runs
         SET status = 'cancelled', error_code = 'member_revoked',
             finished_at = COALESCE(finished_at, {now}), updated_at = {now}
         WHERE firm_id = {firm_id} AND id = {run_id}
           AND status IN ('queued', 'running', {RUN_STATUS_AWAITING_APPROVAL})"
    )
    .update()
    .await;
    Ok(false)
}

async fn mark_run_failed_if_active(firm_id: i64, run_id: i64, error_code: &str) {
    let now = laravel::now().timestamp();
    let _ = laravel::db::query!(
        "UPDATE agent_runs
         SET status = {RUN_STATUS_FAILED}, error_code = COALESCE(error_code, {error_code}),
             finished_at = COALESCE(finished_at, {now}), updated_at = {now}
         WHERE firm_id = {firm_id} AND id = {run_id} AND status IN ('queued', 'running')"
    )
    .update()
    .await;
}

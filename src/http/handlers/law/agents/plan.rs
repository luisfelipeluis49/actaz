use super::*;

#[laravel::input]
#[serde(deny_unknown_fields)]
struct PlanSubtaskInput {
    pub(super) agent_type: String,
    pub(super) objective: String,
}

#[laravel::input]
#[serde(deny_unknown_fields)]
struct UpdatePlanInput {
    pub(super) plan_revision: Option<i64>,
    pub(super) subtasks: Vec<PlanSubtaskInput>,
}

impl ValidatesRequest for UpdatePlanInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }
}

#[laravel::input]
#[serde(deny_unknown_fields)]
struct PlanDecisionInput {
    pub(super) plan_revision: Option<i64>,
}

impl ValidatesRequest for PlanDecisionInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }
}

const WORKFLOW_DISABLED_MSG: &str = "Os fluxos jurídicos especializados estão desativados aguardando revisão jurídica.";

pub async fn update_plan(
    Authenticated(user): Authenticated<User>,
    Params((session_id, run_id)): Params<(i64, i64)>,
    legal_workflows_cfg: Section<LegalWorkflows>,
    request: Request,
) -> laravel::Result<Redirect> {
    Box::pin(update_plan_inner(
        user,
        session_id,
        run_id,
        legal_workflows_cfg.enabled,
        request,
    ))
    .await
}

/// Resolves the firm and the caller's own session, checking the policy.
async fn owned_session(user: &User, session_id: i64) -> laravel::Result<(FirmContext, AgentSession)> {
    let ctx = FirmContext::resolve_for_user(user).await?;
    let session = AgentSession::find_owned(user.id, ctx.firm.id, session_id).await?;
    user.authorize(AgentSessionPolicy::view, &session).await?;
    Ok((ctx, session))
}

async fn lock_run(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    session_id: i64,
    run_id: i64,
) -> laravel::Result<AgentRun> {
    tx.query("SELECT * FROM agent_runs WHERE firm_id = $1 AND session_id = $2 AND id = $3 FOR UPDATE")
        .bind(firm_id)
        .bind(session_id)
        .bind(run_id)
        .select_one_as::<AgentRun>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// Rejects runs that are no longer awaiting approval or whose plan changed since the page loaded.
fn ensure_decidable(run: &AgentRun, expected_revision: Option<i64>, messages: [&str; 2]) -> laravel::Result<()> {
    if run.status != RUN_STATUS_AWAITING_APPROVAL {
        return Err(invalid_field("plan", messages[0]));
    }
    if expected_revision != Some(run.plan_revision) {
        return Err(invalid_field("plan", messages[1]));
    }
    Ok(())
}

struct RevisionEntry<'a> {
    firm_id: i64,
    user_id: i64,
    run_id: i64,
    revision: i64,
    action: &'a str,
    before: Option<String>,
    after: String,
    now: laravel::time::Timestamp,
}

async fn record_revision(entry: RevisionEntry<'_>) -> laravel::Result<()> {
    create!(AgentPlanRevision {
        firm_id: entry.firm_id,
        run_id: entry.run_id,
        user_id: entry.user_id,
        revision: entry.revision,
        action: entry.action.to_string(),
        before_plan_encrypted: entry.before,
        after_plan_encrypted: entry.after,
        created_at: entry.now,
    })
    .await?;
    Ok(())
}

fn ensure_subagent_allowed(
    agent_type: SubagentType,
    workflow_key: Option<&str>,
    workflows_enabled: bool,
) -> laravel::Result<()> {
    let Some(key) = workflow_key else {
        if agent_type.is_legal_workflow() {
            return Err(invalid_field(
                "plan",
                "Subagentes de fluxos jurídicos especializados só podem ser usados em execuções do respectivo fluxo.",
            ));
        }
        return Ok(());
    };
    if !workflows_enabled {
        return Err(invalid_field("plan", WORKFLOW_DISABLED_MSG));
    }
    let Some(spec) = workflow_spec_from_opt(Some(key)) else {
        return Err(invalid_field("plan", "Fluxo jurídico inválido."));
    };
    if agent_type != spec.subagent_type {
        return Err(invalid_field(
            "plan",
            "Todas as subtarefas de um fluxo jurídico devem usar o subagente do fluxo selecionado.",
        ));
    }
    Ok(())
}

fn validate_plan(
    subtasks: Vec<PlanSubtaskInput>,
    workflow_key: Option<&str>,
    workflows_enabled: bool,
) -> laravel::Result<Vec<SubtaskPlan>> {
    if subtasks.is_empty() || subtasks.len() > MAX_SUBTASKS {
        return Err(invalid_field("plan", "O plano deve conter entre 1 e 4 subtarefas."));
    }
    let mut validated_plan = Vec::with_capacity(subtasks.len());
    for item in subtasks {
        let Some(agent_type) = SubagentType::from_str_name(&item.agent_type) else {
            return Err(invalid_field("plan", "Tipo de agente inválido no plano."));
        };
        ensure_subagent_allowed(agent_type, workflow_key, workflows_enabled)?;
        let objective = item.objective.trim().to_string();
        if objective.is_empty() || objective.len() > 2000 {
            return Err(invalid_field(
                "plan",
                "Cada subtarefa deve ter um objetivo entre 1 e 2000 caracteres.",
            ));
        }
        validated_plan.push(SubtaskPlan { agent_type, objective });
    }
    Ok(validated_plan)
}

const EDIT_MESSAGES: [&str; 2] = [
    "Apenas planos aguardando aprovação podem ser editados.",
    "O plano foi alterado em outra aba. Recarregue a página antes de salvar.",
];

const APPROVE_MESSAGES: [&str; 2] = [
    "Este plano não está mais aguardando aprovação.",
    "Este plano já foi alterado ou aprovado em outra aba. Recarregue a página.",
];

async fn update_plan_inner(
    user: User,
    session_id: i64,
    run_id: i64,
    workflows_enabled: bool,
    request: Request,
) -> laravel::Result<Redirect> {
    let (ctx, session) = owned_session(&user, session_id).await?;
    let input: UpdatePlanInput = request.validate().await?;
    save_edited_plan(ctx.firm.id, user.id, session.id, run_id, input, workflows_enabled).await?;
    Ok(Redirect::to(format!("{BASE_PATH}/{}", session.id)).with("status", "Plano atualizado."))
}

async fn save_edited_plan(
    firm_id: i64,
    user_id: i64,
    session_id: i64,
    run_id: i64,
    input: UpdatePlanInput,
    workflows_enabled: bool,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let mut run = lock_run(tx, firm_id, session_id, run_id).await?;
        ensure_decidable(&run, input.plan_revision, EDIT_MESSAGES)?;
        let validated_plan = validate_plan(input.subtasks, run.workflow_key.as_deref(), workflows_enabled)?;
        let after_json = serde_json::to_string(&validated_plan).map_err(|_| laravel::abort(500))?;
        let (next_revision, now) = (run.plan_revision + 1, laravel::now().timestamp());
        record_revision(RevisionEntry {
            firm_id,
            user_id,
            run_id: run.id,
            revision: next_revision,
            action: "edited",
            before: run.plan_json_encrypted.as_deref().map(|s| s.to_string()),
            after: after_json.clone(),
            now,
        })
        .await?;
        update!(run {
            plan_json_encrypted: Some(after_json),
            plan_revision: next_revision,
            updated_at: now,
        })
        .await?;
        Ok(())
    })
    .await
}

pub async fn approve_plan(
    Authenticated(user): Authenticated<User>,
    Params((session_id, run_id)): Params<(i64, i64)>,
    gemini: Section<Gemini>,
    legal_workflows_cfg: Section<LegalWorkflows>,
    request: Request,
) -> laravel::Result<Redirect> {
    Box::pin(approve_plan_inner(
        user,
        session_id,
        run_id,
        gemini,
        legal_workflows_cfg.enabled,
        request,
    ))
    .await
}

async fn approve_plan_inner(
    user: User,
    session_id: i64,
    run_id: i64,
    gemini: Section<Gemini>,
    workflows_enabled: bool,
    request: Request,
) -> laravel::Result<Redirect> {
    let (ctx, session) = owned_session(&user, session_id).await?;
    if !effective_erp_ai_enabled(&gemini, Some(&ctx.firm)) {
        return Err(invalid_field(
            "plan",
            "A IA no ERP não está configurada para este escritório.",
        ));
    }

    let input: PlanDecisionInput = request.validate().await?;
    let firm_id = ctx.firm.id;
    approve_run(
        firm_id,
        user.id,
        session.id,
        run_id,
        input.plan_revision,
        workflows_enabled,
    )
    .await?;

    Box::pin(dispatch_run_or_mark_failed(firm_id, user.id, run_id)).await?;

    Ok(Redirect::to(format!("{BASE_PATH}/{}", session.id)).with("status", "Plano aprovado e enviado para execução."))
}

async fn approve_run(
    firm_id: i64,
    user_id: i64,
    session_id: i64,
    run_id: i64,
    expected_revision: Option<i64>,
    workflows_enabled: bool,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let mut run = lock_run(tx, firm_id, session_id, run_id).await?;
        ensure_decidable(&run, expected_revision, APPROVE_MESSAGES)?;
        if run.workflow_key.is_some() && !workflows_enabled {
            return Err(invalid_field("plan", WORKFLOW_DISABLED_MSG));
        }
        let plan_json = executable_plan_json(&run, workflows_enabled)?;
        let (next_revision, now) = (run.plan_revision + 1, laravel::now().timestamp());
        record_revision(RevisionEntry {
            firm_id,
            user_id,
            run_id: run.id,
            revision: next_revision,
            action: "approved",
            before: Some(plan_json.clone()),
            after: plan_json,
            now,
        })
        .await?;
        update!(run {
            status: RUN_STATUS_QUEUED.to_string(),
            plan_revision: next_revision,
            plan_approved_by_id: Some(user_id),
            plan_approved_at: Some(now),
            updated_at: now,
        })
        .await?;
        Ok(())
    })
    .await
}

/// The stored plan of a run about to execute; it must exist and be valid.
fn executable_plan_json(run: &AgentRun, workflows_enabled: bool) -> laravel::Result<String> {
    let plan_json = run
        .plan_json_encrypted
        .as_deref()
        .map(|s| s.to_string())
        .ok_or_else(|| invalid_field("plan", "Plano ausente para execução."))?;
    let parsed = serde_json::from_str::<Vec<SubtaskPlan>>(&plan_json)
        .map_err(|_| invalid_field("plan", "Plano inválido para execução."))?;
    if parsed.is_empty() || parsed.len() > MAX_SUBTASKS {
        return Err(invalid_field("plan", "O plano deve conter entre 1 e 4 subtarefas."));
    }
    for item in &parsed {
        ensure_subagent_allowed(item.agent_type, run.workflow_key.as_deref(), workflows_enabled)?;
    }
    Ok(plan_json)
}

pub async fn cancel_plan(
    Authenticated(user): Authenticated<User>,
    Params((session_id, run_id)): Params<(i64, i64)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (ctx, session) = owned_session(&user, session_id).await?;
    let input: PlanDecisionInput = request.validate().await?;
    cancel_run(ctx.firm.id, user.id, session.id, run_id, input.plan_revision).await?;

    Ok(Redirect::to(format!("{BASE_PATH}/{}", session.id)).with("status", "Plano cancelado."))
}

const CANCEL_MESSAGES: [&str; 2] = [
    "Este plano não está mais aguardando aprovação.",
    "Este plano já foi alterado em outra aba. Recarregue a página.",
];

fn stored_plan_or_empty(run: &AgentRun) -> String {
    run.plan_json_encrypted
        .as_deref()
        .map_or("[]", |s| s.as_str())
        .to_string()
}

async fn cancel_run(
    firm_id: i64,
    user_id: i64,
    session_id: i64,
    run_id: i64,
    expected_revision: Option<i64>,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let mut run = lock_run(tx, firm_id, session_id, run_id).await?;
        ensure_decidable(&run, expected_revision, CANCEL_MESSAGES)?;
        let plan_json = stored_plan_or_empty(&run);
        let (next_revision, now) = (run.plan_revision + 1, laravel::now().timestamp());
        record_revision(RevisionEntry {
            firm_id,
            user_id,
            run_id: run.id,
            revision: next_revision,
            action: "cancelled",
            before: Some(plan_json.clone()),
            after: plan_json,
            now,
        })
        .await?;
        update!(run {
            status: RUN_STATUS_CANCELLED.to_string(),
            plan_revision: next_revision,
            plan_cancelled_by_id: Some(user_id),
            plan_cancelled_at: Some(now),
            finished_at: Some(now),
            updated_at: now,
        })
        .await?;
        Ok(())
    })
    .await
}

pub async fn approve_proposal(
    Authenticated(user): Authenticated<User>,
    Params((session_id, proposal_id)): Params<(i64, i64)>,
    connector_transport: Inject<dyn ConnectorTransport>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let session = AgentSession::find_owned(user.id, ctx.firm.id, session_id).await?;
    user.authorize(AgentSessionPolicy::view, &session).await?;

    let proposal = AgentProposal::query()
        .filter(
            AgentProposal::firm_id.eq(ctx.firm.id)
                & AgentProposal::session_id.eq(session.id)
                & AgentProposal::id.eq(proposal_id),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    Box::pin(proposals::approve_proposal_with_connector(
        &user,
        ctx.firm.id,
        proposal.id,
        Some(connector_transport.into()),
    ))
    .await?;
    Ok(Redirect::to(format!("{BASE_PATH}/{}", session.id)).with("status", "Proposta aprovada e executada."))
}

pub async fn reject_proposal(
    Authenticated(user): Authenticated<User>,
    Params((session_id, proposal_id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let session = AgentSession::find_owned(user.id, ctx.firm.id, session_id).await?;
    user.authorize(AgentSessionPolicy::view, &session).await?;

    let proposal = AgentProposal::query()
        .filter(
            AgentProposal::firm_id.eq(ctx.firm.id)
                & AgentProposal::session_id.eq(session.id)
                & AgentProposal::id.eq(proposal_id),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    proposals::reject_proposal(&user, ctx.firm.id, proposal.id).await?;
    Ok(Redirect::to(format!("{BASE_PATH}/{}", session.id)).with("status", "Proposta rejeitada."))
}

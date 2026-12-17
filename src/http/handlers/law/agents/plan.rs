use super::*;

#[laravel::input]
#[serde(deny_unknown_fields)]
pub(super) struct PlanSubtaskInput {
    pub(super) agent_type: String,
    pub(super) objective: String,
}

#[laravel::input]
#[serde(deny_unknown_fields)]
pub(super) struct UpdatePlanInput {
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
pub(super) struct PlanDecisionInput {
    pub(super) plan_revision: Option<i64>,
}

impl ValidatesRequest for PlanDecisionInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }
}

pub async fn update_plan(
    Authenticated(user): Authenticated<User>,
    Params((session_id, run_id)): Params<(i64, i64)>,
    request: Request,
) -> laravel::Result<Redirect> {
    Box::pin(update_plan_inner(user, session_id, run_id, request)).await
}

pub(super) async fn update_plan_inner(
    user: User,
    session_id: i64,
    run_id: i64,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let session = AgentSession::find_owned(user.id, ctx.firm.id, session_id).await?;
    user.authorize(AgentSessionPolicy::view, &session).await?;

    let input: UpdatePlanInput = request.validate().await?;
    if input.subtasks.is_empty() || input.subtasks.len() > MAX_SUBTASKS {
        return Err(invalid_field("plan", "O plano deve conter entre 1 e 4 subtarefas."));
    }

    let mut validated_plan = Vec::with_capacity(input.subtasks.len());
    for item in input.subtasks {
        let Some(agent_type) = SubagentType::from_str_name(&item.agent_type) else {
            return Err(invalid_field("plan", "Tipo de agente inválido no plano."));
        };
        let objective = item.objective.trim().to_string();
        if objective.is_empty() || objective.len() > 2000 {
            return Err(invalid_field(
                "plan",
                "Cada subtarefa deve ter um objetivo entre 1 e 2000 caracteres.",
            ));
        }
        validated_plan.push(SubtaskPlan { agent_type, objective });
    }
    let after_json = serde_json::to_string(&validated_plan).map_err(|_| laravel::abort(500))?;
    let firm_id = ctx.firm.id;
    let user_id = user.id;

    db::transaction(async |tx| {
        let mut run = tx
            .query("SELECT * FROM agent_runs WHERE firm_id = $1 AND session_id = $2 AND id = $3 FOR UPDATE")
            .bind(firm_id)
            .bind(session.id)
            .bind(run_id)
            .select_one_as::<AgentRun>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;

        if run.status != RUN_STATUS_AWAITING_APPROVAL {
            return Err(invalid_field(
                "plan",
                "Apenas planos aguardando aprovação podem ser editados.",
            ));
        }
        if input.plan_revision != Some(run.plan_revision) {
            return Err(invalid_field(
                "plan",
                "O plano foi alterado em outra aba. Recarregue a página antes de salvar.",
            ));
        }

        let before_json = run.plan_json_encrypted.as_deref().map(|s| s.to_string());
        let next_revision = run.plan_revision + 1;
        let now = laravel::now().timestamp();

        create!(AgentPlanRevision {
            firm_id: firm_id,
            run_id: run.id,
            user_id: user_id,
            revision: next_revision,
            action: "edited".to_string(),
            before_plan_encrypted: before_json,
            after_plan_encrypted: after_json.clone(),
            created_at: now,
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
    .await?;

    Ok(Redirect::to(format!("{BASE_PATH}/{}", session.id)).with("status", "Plano atualizado."))
}

pub async fn approve_plan(
    Authenticated(user): Authenticated<User>,
    Params((session_id, run_id)): Params<(i64, i64)>,
    gemini: Section<Gemini>,
    request: Request,
) -> laravel::Result<Redirect> {
    Box::pin(approve_plan_inner(user, session_id, run_id, gemini, request)).await
}

pub(super) async fn approve_plan_inner(
    user: User,
    session_id: i64,
    run_id: i64,
    gemini: Section<Gemini>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let session = AgentSession::find_owned(user.id, ctx.firm.id, session_id).await?;
    user.authorize(AgentSessionPolicy::view, &session).await?;

    if !effective_erp_ai_enabled(&gemini, Some(&ctx.firm)) {
        return Err(invalid_field(
            "plan",
            "A IA no ERP não está configurada para este escritório.",
        ));
    }

    let input: PlanDecisionInput = request.validate().await?;
    let firm_id = ctx.firm.id;
    let user_id = user.id;

    db::transaction(async |tx| {
        let mut run = tx
            .query("SELECT * FROM agent_runs WHERE firm_id = $1 AND session_id = $2 AND id = $3 FOR UPDATE")
            .bind(firm_id)
            .bind(session.id)
            .bind(run_id)
            .select_one_as::<AgentRun>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;

        if run.status != RUN_STATUS_AWAITING_APPROVAL {
            return Err(invalid_field("plan", "Este plano não está mais aguardando aprovação."));
        }
        if input.plan_revision != Some(run.plan_revision) {
            return Err(invalid_field(
                "plan",
                "Este plano já foi alterado ou aprovado em outra aba. Recarregue a página.",
            ));
        }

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

        let next_revision = run.plan_revision + 1;
        let now = laravel::now().timestamp();

        create!(AgentPlanRevision {
            firm_id: firm_id,
            run_id: run.id,
            user_id: user_id,
            revision: next_revision,
            action: "approved".to_string(),
            before_plan_encrypted: Some(plan_json.clone()),
            after_plan_encrypted: plan_json,
            created_at: now,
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
    .await?;

    Box::pin(dispatch_run_or_mark_failed(firm_id, user.id, run_id)).await?;

    Ok(Redirect::to(format!("{BASE_PATH}/{}", session.id)).with("status", "Plano aprovado e enviado para execução."))
}

pub async fn cancel_plan(
    Authenticated(user): Authenticated<User>,
    Params((session_id, run_id)): Params<(i64, i64)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let session = AgentSession::find_owned(user.id, ctx.firm.id, session_id).await?;
    user.authorize(AgentSessionPolicy::view, &session).await?;

    let input: PlanDecisionInput = request.validate().await?;
    let firm_id = ctx.firm.id;
    let user_id = user.id;

    db::transaction(async |tx| {
        let mut run = tx
            .query("SELECT * FROM agent_runs WHERE firm_id = $1 AND session_id = $2 AND id = $3 FOR UPDATE")
            .bind(firm_id)
            .bind(session.id)
            .bind(run_id)
            .select_one_as::<AgentRun>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;

        if run.status != RUN_STATUS_AWAITING_APPROVAL {
            return Err(invalid_field("plan", "Este plano não está mais aguardando aprovação."));
        }
        if input.plan_revision != Some(run.plan_revision) {
            return Err(invalid_field(
                "plan",
                "Este plano já foi alterado em outra aba. Recarregue a página.",
            ));
        }

        let plan_json = run
            .plan_json_encrypted
            .as_deref()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "[]".to_string());
        let next_revision = run.plan_revision + 1;
        let now = laravel::now().timestamp();

        create!(AgentPlanRevision {
            firm_id: firm_id,
            run_id: run.id,
            user_id: user_id,
            revision: next_revision,
            action: "cancelled".to_string(),
            before_plan_encrypted: Some(plan_json.clone()),
            after_plan_encrypted: plan_json,
            created_at: now,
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
    .await?;

    Ok(Redirect::to(format!("{BASE_PATH}/{}", session.id)).with("status", "Plano cancelado."))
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

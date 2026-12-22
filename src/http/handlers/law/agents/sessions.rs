use super::*;

pub async fn index(
    Authenticated(user): Authenticated<User>,
    gemini: Section<Gemini>,
    legal_workflows_cfg: Section<LegalWorkflows>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(AgentSessionPolicy::view_any, ctx.firm.id).await?;

    let ai_enabled = effective_erp_ai_enabled(&gemini, Some(&ctx.firm));
    let session_items = owned_session_items(ctx.firm.id, user.id).await?;
    let cases = list_visible_cases_for_picker(&user, ctx.firm.id).await?;
    let (can_audit, audit_sessions) = load_audit_sessions(user.id, ctx.firm.id).await?;

    Ok(inertia::render(
        "Erp/Law/Assistente",
        props! {
            firm_name => ctx.firm.name,
            ai_enabled => ai_enabled,
            legal_workflows_enabled => legal_workflows_cfg.enabled,
            legal_workflows => legal_workflow_catalog(),
            sessions => session_items,
            cases => cases,
            can_audit => can_audit,
            audit_sessions => audit_sessions,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn owned_session_items(firm_id: i64, user_id: i64) -> laravel::Result<Vec<Value>> {
    let sessions = AgentSession::query()
        .filter(AgentSession::firm_id.eq(firm_id) & AgentSession::user_id.eq(user_id))
        .order_by(AgentSession::updated_at.desc())
        .limit(50)
        .get()
        .await?;
    Ok(sessions.into_iter().map(session_item).collect())
}

async fn load_audit_sessions(user_id: i64, firm_id: i64) -> laravel::Result<(bool, Vec<Value>)> {
    let can_audit = FirmUser::user_has_permission(user_id, firm_id, AUDIT_AGENTS_PERMISSION)
        .await
        .unwrap_or(false);
    let audit_sessions = if can_audit {
        audit_session_items(firm_id).await?
    } else {
        Vec::new()
    };
    Ok((can_audit, audit_sessions))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    gemini: Section<Gemini>,
    legal_workflows_cfg: Section<LegalWorkflows>,
    client: Client,
    request: SecureMultipartRequest,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(AgentSessionPolicy::create, ctx.firm.id).await?;

    if !effective_erp_ai_enabled(&gemini, Some(&ctx.firm)) {
        return Err(invalid_field(
            "prompt",
            "A IA no ERP não está configurada para este escritório.",
        ));
    }

    let firm_id = ctx.firm.id;
    let workflows_enabled = legal_workflows_cfg.enabled;
    let created = Box::pin(prepare_and_create_session(&user, &ctx.firm, workflows_enabled, request)).await?;
    drop(ctx);

    let run_id = created.run_id;
    Box::pin(dispatch_run_or_mark_failed(firm_id, user.id, run_id)).await?;

    let page = session_page(created.session_id);
    client
        .answer_run(&user, firm_id, run_id, StatusCode::CREATED, page)
        .await
}

fn session_item(s: AgentSession) -> Value {
    json!({
        "id": s.id,
        "title": s.title_encrypted.as_str(),
        "legal_case_id": s.legal_case_id,
        "created_at": s.created_at.to_string(),
        "updated_at": s.updated_at.to_string(),
    })
}

async fn audit_session_items(firm_id: i64) -> laravel::Result<Vec<Value>> {
    let sessions = AgentSession::query()
        .filter(AgentSession::firm_id.eq(firm_id))
        .order_by(AgentSession::updated_at.desc())
        .limit(30)
        .get()
        .await?;
    Ok(sessions
        .into_iter()
        .map(|s| {
            json!({
                "id": s.id,
                "user_id": s.user_id,
                "legal_case_id": s.legal_case_id,
                "updated_at": s.updated_at.to_string(),
            })
        })
        .collect())
}

fn resolve_workflow_spec(
    raw: Option<&str>,
    legal_workflows_enabled: bool,
    legal_case_id: Option<i64>,
) -> laravel::Result<Option<&'static LegalWorkflowSpec>> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if !legal_workflows_enabled {
        return Err(invalid_field(
            "workflow_key",
            "Os fluxos jurídicos especializados aguardam revisão jurídica antes da ativação.",
        ));
    }
    let workflow = LegalWorkflowKey::from_str_name(trimmed)
        .ok_or_else(|| invalid_field("workflow_key", "Fluxo jurídico inválido."))?;
    let spec = workflow.spec();
    if spec.requires_case && legal_case_id.is_none() {
        return Err(invalid_field(
            "legal_case_id",
            "Selecione um processo para executar o resumo de publicações.",
        ));
    }
    Ok(Some(spec))
}

#[inline(never)]
async fn prepare_and_create_session(
    user: &User,
    firm: &crate::models::Firm,
    legal_workflows_enabled: bool,
    request: SecureMultipartRequest,
) -> laravel::Result<CreatedRun> {
    let firm_id = firm.id;
    let req = Box::pin(parse_run_request(
        firm,
        request,
        "Descreva a tarefa ou pergunta para o Assistente.",
    ))
    .await?;
    let field = |name: &str| req.upload.fields.get(name).map(String::as_str);
    let new_session = NewSession {
        firm_id,
        user_id: user.id,
        legal_case_id: parse_optional_id(field("legal_case_id"), "legal_case_id", "Processo inválido.")?,
        contact_id: parse_optional_id(field("contact_id"), "contact_id", "Contato inválido.")?,
    };
    let workflow = resolve_workflow_spec(
        field("workflow_key"),
        legal_workflows_enabled,
        new_session.legal_case_id,
    )?;
    let linked_case = find_linked_case(user, firm_id, new_session.legal_case_id).await?;
    ensure_contact_visible(user, firm_id, new_session.contact_id).await?;
    let files = prepare_attachments(firm_id, req.upload.files, linked_case.as_ref()).await?;
    let new_request = NewRequest {
        prompt: req.prompt,
        routing_mode: req.routing_mode,
        workflow,
        files: &files,
    };
    let created = start_session(new_session, new_request).await;
    let created = finish_run_creation(firm_id, &files, created).await?;
    record_workflow_started(firm_id, user.id, created.run_id, workflow).await?;
    Ok(created)
}

async fn record_workflow_started(
    firm_id: i64,
    user_id: i64,
    run_id: i64,
    workflow_spec: Option<&'static LegalWorkflowSpec>,
) -> laravel::Result<()> {
    let Some(spec) = workflow_spec else {
        return Ok(());
    };
    record_activity(
        Some(firm_id),
        Some(user_id),
        "agent.workflow.started",
        Some("agent_run"),
        Some(run_id),
        json!({
            "workflow_key": spec.key,
            "prompt_version": spec.prompt_version,
            "run_id": run_id,
        }),
    )
    .await?;
    Ok(())
}

async fn find_linked_case(user: &User, firm_id: i64, case_id: Option<i64>) -> laravel::Result<Option<LegalCase>> {
    let Some(case_id) = case_id else {
        return Ok(None);
    };
    if !LegalCasePolicy::view_any(user, firm_id).await {
        return Err(laravel::abort(404));
    }
    let legal_case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
    if !LegalCasePolicy::view(user, &legal_case).await {
        return Err(laravel::abort(404));
    }
    Ok(Some(legal_case))
}

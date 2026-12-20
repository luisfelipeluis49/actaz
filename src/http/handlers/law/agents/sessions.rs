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
    request: SecureMultipartRequest,
) -> laravel::Result<Redirect> {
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
    let (session_id, run_id) =
        Box::pin(prepare_and_create_session(&user, &ctx.firm, workflows_enabled, request)).await?;
    drop(ctx);

    Box::pin(dispatch_run_or_mark_failed(firm_id, user.id, run_id)).await?;

    Ok(Redirect::to(format!("{BASE_PATH}/{session_id}")))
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
            "Os fluxos jurídicos especializados aguardam revisão jurídica antes da ativação (LEGAL_WORKFLOWS_ENABLED=false).",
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
) -> laravel::Result<(i64, i64)> {
    let firm_id = firm.id;
    let req = Box::pin(parse_run_request(
        firm,
        request,
        "Descreva a tarefa ou pergunta para o Assistente.",
    ))
    .await?;
    let legal_case_id = parse_optional_case_id(req.upload.fields.get("legal_case_id").map(String::as_str))?;
    let workflow_spec = resolve_workflow_spec(
        req.upload.fields.get("workflow_key").map(String::as_str),
        legal_workflows_enabled,
        legal_case_id,
    )?;
    let linked_case = find_linked_case(user, firm_id, legal_case_id).await?;
    let prepared_docs = prepare_attachments(firm_id, req.upload.files, linked_case.as_ref()).await?;
    let created = create_session_and_run(
        user,
        firm_id,
        legal_case_id,
        (req.prompt, req.routing_mode),
        workflow_spec,
        &prepared_docs,
    )
    .await?;
    record_workflow_started(firm_id, user.id, created.1, workflow_spec).await?;
    Ok(created)
}

async fn create_session_and_run(
    user: &User,
    firm_id: i64,
    legal_case_id: Option<i64>,
    (prompt, routing_mode): (String, UserRoutingMode),
    workflow_spec: Option<&'static LegalWorkflowSpec>,
    prepared_docs: &[vault::PreparedDocument],
) -> laravel::Result<(i64, i64)> {
    let title_preview: String = prompt.chars().take(80).collect();
    let tx_result = db::transaction(async |tx| {
        let session = create!(AgentSession {
            firm_id: firm_id,
            user_id: user.id,
            legal_case_id: legal_case_id,
            title_encrypted: title_preview,
        })
        .await?;
        let new_run = NewRun {
            firm_id,
            user_id: user.id,
            session_id: session.id,
            legal_case_id,
            prompt,
            routing_mode,
            workflow_key: workflow_spec.map(|s| s.key.to_string()),
            prompt_version: workflow_spec.map(|s| s.prompt_version.to_string()),
            prepared_docs,
        };
        let (run_id, doc_ids) = insert_run(tx, new_run).await?;
        Ok(((session.id, run_id), doc_ids))
    })
    .await;
    finish_run_transaction(firm_id, prepared_docs, tx_result).await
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

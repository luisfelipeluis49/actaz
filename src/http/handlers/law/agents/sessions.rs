use super::*;

pub async fn index(Authenticated(user): Authenticated<User>, gemini: Section<Gemini>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(AgentSessionPolicy::view_any, ctx.firm.id).await?;

    let ai_enabled = effective_erp_ai_enabled(&gemini, Some(&ctx.firm));
    let sessions = AgentSession::query()
        .filter(AgentSession::firm_id.eq(ctx.firm.id) & AgentSession::user_id.eq(user.id))
        .order_by(AgentSession::updated_at.desc())
        .limit(50)
        .get()
        .await?;

    let session_items: Vec<Value> = sessions
        .into_iter()
        .map(|s| {
            json!({
                "id": s.id,
                "title": s.title_encrypted.as_str(),
                "legal_case_id": s.legal_case_id,
                "created_at": s.created_at.to_string(),
                "updated_at": s.updated_at.to_string(),
            })
        })
        .collect();

    let cases = list_visible_cases_for_picker(&user, ctx.firm.id).await?;
    let can_audit = FirmUser::user_has_permission(user.id, ctx.firm.id, AUDIT_AGENTS_PERMISSION)
        .await
        .unwrap_or(false);
    let audit_sessions: Vec<Value> = if can_audit {
        AgentSession::query()
            .filter(AgentSession::firm_id.eq(ctx.firm.id))
            .order_by(AgentSession::updated_at.desc())
            .limit(30)
            .get()
            .await?
            .into_iter()
            .map(|s| {
                json!({
                    "id": s.id,
                    "user_id": s.user_id,
                    "legal_case_id": s.legal_case_id,
                    "updated_at": s.updated_at.to_string(),
                })
            })
            .collect()
    } else {
        Vec::new()
    };

    Ok(inertia::render(
        "Erp/Law/Assistente",
        props! {
            firm_name => ctx.firm.name,
            ai_enabled => ai_enabled,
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

pub async fn store(
    Authenticated(user): Authenticated<User>,
    gemini: Section<Gemini>,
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
    let (session_id, run_id) = Box::pin(prepare_and_create_session(&user, &ctx.firm, request)).await?;
    drop(ctx);

    Box::pin(dispatch_run_or_mark_failed(firm_id, user.id, run_id)).await?;

    Ok(Redirect::to(format!("{BASE_PATH}/{session_id}")))
}

#[inline(never)]
pub(super) async fn prepare_and_create_session(
    user: &User,
    firm: &crate::models::Firm,
    request: SecureMultipartRequest,
) -> laravel::Result<(i64, i64)> {
    let firm_id = firm.id;
    let upload = Box::pin(secure_upload::parse_multi(
        request,
        "attachments",
        MAX_DOCUMENT_BYTES,
        MAX_ATTACHMENTS_PER_RUN,
        MAX_INLINE_REQUEST_RAW_BYTES,
    ))
    .await?;

    let prompt = validate_prompt(
        upload.fields.get("prompt").map(String::as_str).unwrap_or(""),
        "Descreva a tarefa ou pergunta para o Assistente.",
    )?;
    let routing_mode = parse_routing_mode(upload.fields.get("routing_mode").map(String::as_str))?;
    Box::pin(ensure_new_run_allowed(
        firm,
        prompt.len(),
        !upload.files.is_empty(),
        routing_mode,
    ))
    .await?;
    let legal_case_id = parse_optional_case_id(upload.fields.get("legal_case_id").map(String::as_str))?;

    let linked_case = if let Some(case_id) = legal_case_id {
        if !LegalCasePolicy::view_any(user, firm_id).await {
            return Err(laravel::abort(404));
        }
        let legal_case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
        if !LegalCasePolicy::view(user, &legal_case).await {
            return Err(laravel::abort(404));
        }
        Some(legal_case)
    } else {
        None
    };

    validate_attachments_for_case(&upload.files, linked_case.as_ref())?;

    let title_preview: String = prompt.chars().take(80).collect();
    let prepared_docs = Box::pin(prepare_run_attachments(firm_id, upload.files)).await?;

    let tx_result = db::transaction(async |tx| {
        let session = create!(AgentSession {
            firm_id: firm_id,
            user_id: user.id,
            legal_case_id: legal_case_id,
            title_encrypted: title_preview,
        })
        .await?;

        let run = create!(AgentRun {
            firm_id: firm_id,
            session_id: session.id,
            user_id: user.id,
            legal_case_id: legal_case_id,
            status: RUN_STATUS_QUEUED.to_string(),
            prompt_encrypted: prompt.clone(),
            routing_mode: routing_mode.as_str().to_string(),
            token_budget: DEFAULT_TOKEN_BUDGET as i64,
            tokens_used: 0,
        })
        .await?;

        let doc_ids = Box::pin(insert_run_attachments(
            tx,
            firm_id,
            user.id,
            session.id,
            run.id,
            legal_case_id,
            &prepared_docs,
        ))
        .await?;

        create!(AgentMessageRecord {
            firm_id: firm_id,
            session_id: session.id,
            run_id: run.id,
            subtask_id: None,
            role: "user".to_string(),
            content_encrypted: prompt,
            created_at: laravel::now().timestamp(),
        })
        .await?;

        Ok((session.id, run.id, doc_ids))
    })
    .await;

    let (session_id, run_id, doc_ids) = match tx_result {
        Ok(ids) => ids,
        Err(err) => {
            cleanup_prepared_objects(&prepared_docs).await;
            return Err(err);
        }
    };

    for doc_id in doc_ids {
        Box::pin(vault::dispatch_rag_index(firm_id, doc_id)).await;
    }

    Ok((session_id, run_id))
}

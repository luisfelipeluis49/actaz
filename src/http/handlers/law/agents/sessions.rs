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

    let session_items: Vec<Value> = sessions.into_iter().map(session_item).collect();
    let cases = list_visible_cases_for_picker(&user, ctx.firm.id).await?;
    let can_audit = FirmUser::user_has_permission(user.id, ctx.firm.id, AUDIT_AGENTS_PERMISSION)
        .await
        .unwrap_or(false);
    let audit_sessions = if can_audit {
        audit_session_items(ctx.firm.id).await?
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

#[inline(never)]
async fn prepare_and_create_session(
    user: &User,
    firm: &crate::models::Firm,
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
    let linked_case = find_linked_case(user, firm_id, legal_case_id).await?;
    let title_preview: String = req.prompt.chars().take(80).collect();
    let prepared_docs = prepare_attachments(firm_id, req.upload.files, linked_case.as_ref()).await?;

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
            prompt: req.prompt,
            routing_mode: req.routing_mode,
            prepared_docs: &prepared_docs,
        };
        let (run_id, doc_ids) = insert_run(tx, new_run).await?;
        Ok(((session.id, run_id), doc_ids))
    })
    .await;
    finish_run_transaction(firm_id, &prepared_docs, tx_result).await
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

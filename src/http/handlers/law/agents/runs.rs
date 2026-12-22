use super::run_view::run_items;
use super::*;

pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params(session_id): Params<i64>,
    gemini: Section<Gemini>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let session = AgentSession::find_owned(user.id, ctx.firm.id, session_id).await?;
    user.authorize(AgentSessionPolicy::view, &session).await?;

    let ai_enabled = effective_erp_ai_enabled(&gemini, Some(&ctx.firm));
    let run_items = recent_run_items(&user, ctx.firm.id, &session).await?;
    let session_case_is_sealed = session_case_is_sealed(&user, ctx.firm.id, &session).await;
    Ok(inertia::render(
        "Erp/Law/AssistenteSession",
        props! {
            firm_name => ctx.firm.name,
            ai_enabled => ai_enabled,
            agent_types => agent_types(),
            session => json!({
                "id": session.id,
                "title": session.title_encrypted.as_str(),
                "legal_case_id": session.legal_case_id,
                "is_sealed": session_case_is_sealed,
                "created_at": session.created_at.to_string(),
            }),
            runs => run_items,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn recent_run_items(user: &User, firm_id: i64, session: &AgentSession) -> laravel::Result<Vec<Value>> {
    let runs = AgentRun::query()
        .filter(AgentRun::firm_id.eq(firm_id) & AgentRun::session_id.eq(session.id))
        .order_by(AgentRun::id.desc())
        .limit(20)
        .get()
        .await?;
    Box::pin(run_items(user, firm_id, runs)).await
}

pub(super) fn agent_types() -> Vec<Value> {
    SubagentType::ALL
        .into_iter()
        .map(|t| json!({ "value": t.as_str(), "label": t.label_pt() }))
        .collect()
}

async fn session_case_is_sealed(user: &User, firm_id: i64, session: &AgentSession) -> bool {
    match session.legal_case_id {
        Some(case_id) => LegalCase::find_visible(user.id, firm_id, case_id)
            .await
            .map(|c| c.is_sealed)
            .unwrap_or(false),
        None => false,
    }
}

pub async fn store_run(
    Authenticated(user): Authenticated<User>,
    Params(session_id): Params<i64>,
    gemini: Section<Gemini>,
    client: Client,
    request: SecureMultipartRequest,
) -> laravel::Result<Response> {
    let (ctx, mut session) = owned_session(&user, session_id).await?;
    if !effective_erp_ai_enabled(&gemini, Some(&ctx.firm)) {
        return Err(invalid_field(
            "prompt",
            "A IA no ERP não está configurada para este escritório.",
        ));
    }

    let created = Box::pin(prepare_and_create_followup_run(&user, &ctx.firm, &mut session, request)).await?;

    let (firm_id, run_id) = (ctx.firm.id, created.run_id);
    drop(ctx);
    Box::pin(dispatch_run_or_mark_failed(firm_id, user.id, run_id)).await?;

    client
        .answer_run(&user, firm_id, run_id, StatusCode::CREATED, session_page(session.id))
        .await
}

#[inline(never)]
async fn prepare_and_create_followup_run(
    user: &User,
    firm: &crate::models::Firm,
    session: &mut AgentSession,
    request: SecureMultipartRequest,
) -> laravel::Result<CreatedRun> {
    let firm_id = firm.id;
    let req = Box::pin(parse_run_request(
        firm,
        request,
        "Descreva a próxima solicitação para o Assistente.",
    ))
    .await?;
    if req
        .upload
        .fields
        .get("workflow_key")
        .is_some_and(|v| !v.trim().is_empty())
    {
        return Err(invalid_field(
            "workflow_key",
            "Fluxos jurídicos especializados devem ser iniciados em uma nova sessão.",
        ));
    }
    let linked_case = match session.legal_case_id {
        Some(case_id) => Some(LegalCase::find_visible(user.id, firm_id, case_id).await?),
        None => None,
    };
    ensure_contact_visible(user, firm_id, session.contact_id).await?;
    let files = prepare_attachments(firm_id, req.upload.files, linked_case.as_ref()).await?;
    let new_request = NewRequest {
        prompt: req.prompt,
        routing_mode: req.routing_mode,
        workflow: None,
        files: &files,
    };
    let created = continue_session(session, new_request).await;
    finish_run_creation(firm_id, &files, created).await
}

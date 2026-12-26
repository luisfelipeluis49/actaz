use super::*;

pub(super) fn parse_routing_mode(raw: Option<&str>) -> laravel::Result<UserRoutingMode> {
    let value = raw.unwrap_or("automatico");
    UserRoutingMode::from_str_name(value).ok_or_else(|| invalid_field("routing_mode", "Modo de roteamento inválido."))
}

pub(super) async fn ensure_new_run_allowed(
    firm: &crate::models::Firm,
    estimated_input_chars: usize,
    has_attachments: bool,
    routing_mode: UserRoutingMode,
) -> laravel::Result<()> {
    let firm_settings = FirmRoutingSettings::from_firm(firm);
    let usage = FirmMonthlyUsage::load(firm.id).await?;
    let is_read_only = firm
        .public_site_identity
        .as_ref()
        .is_some_and(|identity| identity.erp_ai_auto_run_read_only);
    if let Err(blocked) = agent_routing::select(
        &RoutingPurpose::Orquestrador,
        &RoutingFeatures {
            estimated_input_chars,
            has_attachments,
            user_mode: Some(routing_mode),
            is_read_only,
            ..Default::default()
        },
        &firm_settings,
        &usage,
    ) {
        return Err(invalid_field("prompt", blocked.pt_br_message()));
    }
    Ok(())
}

pub(super) fn validate_prompt(raw: &str, required_msg: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(invalid_field("prompt", required_msg));
    }
    let len = trimmed.chars().count();
    if len < 3 {
        return Err(invalid_field("prompt", "Escreva pelo menos 3 caracteres."));
    }
    if is_placeholder(trimmed) {
        return Err(invalid_field(
            "prompt",
            "Estas palavras são o aviso de um texto ilegível. Digite outro texto.",
        ));
    }
    if len > 4000 {
        return Err(invalid_field("prompt", "Use no máximo 4000 caracteres."));
    }
    Ok(trimmed.to_string())
}

pub(super) fn parse_optional_id(raw: Option<&str>, field: &str, message: &str) -> laravel::Result<Option<i64>> {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    val.parse::<i64>().map(Some).map_err(|_| invalid_field(field, message))
}

/// 404 unless the contact belongs to the firm, still has its data and the user may see contacts.
pub(super) async fn ensure_contact_visible(user: &User, firm_id: i64, contact_id: Option<i64>) -> laravel::Result<()> {
    let Some(contact_id) = contact_id else {
        return Ok(());
    };
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(contact_id) & Contact::anonymized_at.is_null())
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !ContactPolicy::view(user, &contact).await {
        return Err(laravel::abort(404));
    }
    Ok(())
}

pub(super) fn session_page(session_id: i64) -> Redirect {
    Redirect::to(format!("{BASE_PATH}/{session_id}"))
}

/// Resolves the firm and the caller's own session, checking the policy.
pub(super) async fn owned_session(user: &User, session_id: i64) -> laravel::Result<(FirmContext, AgentSession)> {
    let ctx = FirmContext::resolve_for_user(user).await?;
    let session = AgentSession::find_owned(user.id, ctx.firm.id, session_id).await?;
    user.authorize(AgentSessionPolicy::view, &session).await?;
    Ok((ctx, session))
}

/// One of the user's own runs; 404 for any other run.
pub(super) async fn find_own_run(firm_id: i64, user_id: i64, run_id: i64) -> laravel::Result<AgentRun> {
    AgentRun::query()
        .filter(AgentRun::id.eq(run_id) & AgentRun::firm_id.eq(firm_id) & AgentRun::user_id.eq(user_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

#[inline(never)]
pub(super) async fn prepare_run_attachments(
    firm_id: i64,
    files: Vec<SecureFile>,
) -> laravel::Result<Vec<vault::PreparedDocument>> {
    let mut prepared = Vec::with_capacity(files.len());
    for file in files {
        match vault::prepare_attachment_bytes(firm_id, "Anexo do Assistente", file.bytes, file.content_type.as_deref())
            .await
        {
            Ok(doc) => prepared.push(doc),
            Err(err) => {
                cleanup_prepared_objects(&prepared).await;
                return Err(err);
            }
        }
    }
    Ok(prepared)
}

pub(super) async fn cleanup_prepared_objects(prepared: &[vault::PreparedDocument]) {
    if let Ok(disk) = storage::disk(VAULT_DISK) {
        for doc in prepared {
            let _ = disk.delete(&doc.storage_path).await;
        }
    }
}

pub(super) async fn dispatch_run_or_mark_failed(firm_id: i64, user_id: i64, run_id: i64) -> laravel::Result<()> {
    if let Err(err) = Box::pin(
        dispatch(RunAgentSession {
            firm_id,
            user_id,
            run_id,
        })
        .into_future(),
    )
    .await
    {
        let now = laravel::now().timestamp();
        let _ = db::query!(
            "UPDATE agent_runs
             SET status = 'failed', error_code = 'dispatch_failed', finished_at = {now}, updated_at = {now}
             WHERE firm_id = {firm_id} AND id = {run_id} AND status = 'queued'"
        )
        .update()
        .await;
        return Err(err);
    }
    Ok(())
}

pub(super) fn invalid_field(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

/// A validated prompt submission: form fields, attachments, prompt text and routing mode.
pub(super) struct RunRequest {
    pub upload: secure_upload::SecureMultiUpload,
    pub prompt: String,
    pub routing_mode: UserRoutingMode,
}

#[inline(never)]
pub(super) async fn parse_run_request(
    firm: &crate::models::Firm,
    request: SecureMultipartRequest,
    missing_prompt_msg: &str,
) -> laravel::Result<RunRequest> {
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
        missing_prompt_msg,
    )?;
    let routing_mode = parse_routing_mode(upload.fields.get("routing_mode").map(String::as_str))?;
    Box::pin(ensure_new_run_allowed(
        firm,
        prompt.len(),
        !upload.files.is_empty(),
        routing_mode,
    ))
    .await?;
    Ok(RunRequest {
        upload,
        prompt,
        routing_mode,
    })
}

/// Checks the attachments against the linked case, then stores them ready for the transaction.
pub(super) async fn prepare_attachments(
    firm_id: i64,
    files: Vec<SecureFile>,
    linked_case: Option<&LegalCase>,
) -> laravel::Result<Vec<vault::PreparedDocument>> {
    validate_attachments_for_case(&files, linked_case)?;
    Box::pin(prepare_run_attachments(firm_id, files)).await
}

/// Removes the stored files when the run was not created, otherwise queues their indexing.
pub(super) async fn finish_run_creation(
    firm_id: i64,
    prepared_docs: &[vault::PreparedDocument],
    created: laravel::Result<CreatedRun>,
) -> laravel::Result<CreatedRun> {
    let created = match created {
        Ok(created) => created,
        Err(err) => {
            cleanup_prepared_objects(prepared_docs).await;
            return Err(err);
        }
    };
    for document_id in &created.document_ids {
        Box::pin(vault::dispatch_rag_index(firm_id, *document_id)).await;
    }
    Ok(created)
}

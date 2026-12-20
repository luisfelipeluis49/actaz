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
    if len > 4000 {
        return Err(invalid_field("prompt", "Use no máximo 4000 caracteres."));
    }
    Ok(trimmed.to_string())
}

pub(super) fn parse_optional_case_id(raw: Option<&str>) -> laravel::Result<Option<i64>> {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    val.parse::<i64>()
        .map(Some)
        .map_err(|_| invalid_field("legal_case_id", "Processo inválido."))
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

#[inline(never)]
pub(super) async fn insert_run_attachments(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    session_id: i64,
    run_id: i64,
    legal_case_id: Option<i64>,
    prepared_docs: &[vault::PreparedDocument],
) -> laravel::Result<Vec<i64>> {
    let mut doc_ids = Vec::with_capacity(prepared_docs.len());
    let doc_input = NewDocument {
        title: "Anexo do Assistente",
        kind: "other",
        legal_case_id,
        contact_id: None,
        uploaded_by_id: Some(user_id),
        retention_obligation: false,
        source_filing_proof_id: None,
        record_upload: true,
    };
    for prepared in prepared_docs {
        let doc_id = vault::insert_prepared(tx, prepared, &doc_input, None).await?;
        create!(AgentRunAttachment {
            firm_id,
            session_id,
            run_id,
            vault_document_id: doc_id,
            mime_type: prepared.mime_type.clone(),
            size_bytes: prepared.size_bytes,
        })
        .await?;
        doc_ids.push(doc_id);
    }
    Ok(doc_ids)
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

/// Where and for whom a new run is created.
pub(super) struct NewRun<'a> {
    pub firm_id: i64,
    pub user_id: i64,
    pub session_id: i64,
    pub legal_case_id: Option<i64>,
    pub prompt: String,
    pub routing_mode: UserRoutingMode,
    pub workflow_key: Option<String>,
    pub prompt_version: Option<String>,
    pub prepared_docs: &'a [vault::PreparedDocument],
}

async fn create_run(new: &NewRun<'_>) -> laravel::Result<AgentRun> {
    create!(AgentRun {
        firm_id: new.firm_id,
        session_id: new.session_id,
        user_id: new.user_id,
        legal_case_id: new.legal_case_id,
        status: RUN_STATUS_QUEUED.to_string(),
        prompt_encrypted: new.prompt.clone(),
        routing_mode: new.routing_mode.as_str().to_string(),
        workflow_key: new.workflow_key.clone(),
        prompt_version: new.prompt_version.clone(),
        token_budget: DEFAULT_TOKEN_BUDGET as i64,
        tokens_used: 0,
    })
    .await
}

/// Inserts the queued run, its attachments and the user message; returns the run and document ids.
#[inline(never)]
pub(super) async fn insert_run(tx: &mut db::Transaction<'_>, new: NewRun<'_>) -> laravel::Result<(i64, Vec<i64>)> {
    let run = create_run(&new).await?;
    let doc_ids = Box::pin(insert_run_attachments(
        tx,
        new.firm_id,
        new.user_id,
        new.session_id,
        run.id,
        new.legal_case_id,
        new.prepared_docs,
    ))
    .await?;
    create!(AgentMessageRecord {
        firm_id: new.firm_id,
        session_id: new.session_id,
        run_id: run.id,
        subtask_id: None,
        role: "user".to_string(),
        content_encrypted: new.prompt,
        created_at: laravel::now().timestamp(),
    })
    .await?;
    Ok((run.id, doc_ids))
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

/// Cleans up prepared objects when the transaction failed, otherwise queues RAG indexing.
pub(super) async fn finish_run_transaction<T>(
    firm_id: i64,
    prepared_docs: &[vault::PreparedDocument],
    tx_result: laravel::Result<(T, Vec<i64>)>,
) -> laravel::Result<T> {
    let (created, doc_ids) = match tx_result {
        Ok(ids) => ids,
        Err(err) => {
            cleanup_prepared_objects(prepared_docs).await;
            return Err(err);
        }
    };
    for doc_id in doc_ids {
        Box::pin(vault::dispatch_rag_index(firm_id, doc_id)).await;
    }
    Ok(created)
}

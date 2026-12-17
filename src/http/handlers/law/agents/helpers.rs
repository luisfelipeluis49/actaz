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

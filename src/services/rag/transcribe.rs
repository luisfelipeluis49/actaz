use super::*;

/// Indexes a Vault document if it is active, unsealed, and has extractable text.
#[inline(never)]
pub async fn index_vault_document(
    firm_id: i64,
    document_id: i64,
    provider: &dyn LlmProvider,
    model: &str,
    dimensions: u16,
) -> laravel::Result<usize> {
    let Some(doc) = VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(document_id))
        .first()
        .await?
    else {
        purge_source(firm_id, SOURCE_VAULT_DOCUMENT, document_id).await?;
        return Ok(0);
    };

    if doc.deleted_at.is_some() || doc.erased_at.is_some() || doc.confidentiality_level == crate::models::LEVEL_SIGILOSO
    {
        purge_source(firm_id, SOURCE_VAULT_DOCUMENT, document_id).await?;
        return Ok(0);
    }

    let is_agent_run_attachment: bool = db::query!(
        "SELECT EXISTS(SELECT 1 FROM agent_run_attachments WHERE firm_id = {firm_id} AND vault_document_id = {document_id})"
    )
    .scalar()
    .await?
    .unwrap_or(false);
    if is_agent_run_attachment {
        purge_source(firm_id, SOURCE_VAULT_DOCUMENT, document_id).await?;
        return Ok(0);
    }

    if let Some(case_id) = doc.legal_case_id
        && is_case_sealed_or_missing(firm_id, case_id).await?
    {
        purge_source(firm_id, SOURCE_VAULT_DOCUMENT, document_id).await?;
        return Ok(0);
    }

    let bytes = Box::pin(vault::contents(&doc)).await?;
    let extracted = match extract::extract_text(&doc.mime_type, &bytes) {
        Some(text) => text,
        None => match doc.transcript_encrypted.as_ref() {
            Some(transcript) if !transcript.as_str().trim().is_empty() => transcript.as_str().trim().to_string(),
            _ => {
                purge_source(firm_id, SOURCE_VAULT_DOCUMENT, document_id).await?;
                if is_transcribable_mime(&doc.mime_type) {
                    Box::pin(dispatch_transcribe_vault_document(firm_id, document_id)).await;
                }
                return Ok(0);
            }
        },
    };

    let title = vault::title(&doc)?;
    let full_text = format!("{title}\n\n{extracted}");
    upsert_source_chunks(
        firm_id,
        SOURCE_VAULT_DOCUMENT,
        document_id,
        doc.legal_case_id,
        &full_text,
        provider,
        model,
        dimensions,
    )
    .await
}

pub fn is_transcribable_mime(mime_type: &str) -> bool {
    let mime = mime_type.trim().to_ascii_lowercase();
    mime == "application/pdf" || mime.starts_with("image/") || mime.starts_with("audio/")
}

pub fn content_part_for_bytes(mime_type: &str, bytes: &[u8]) -> Option<ContentPart> {
    let mime = mime_type.trim().to_ascii_lowercase();
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    if mime == "application/pdf" {
        Some(ContentPart::Document { mime_type: mime, data })
    } else if mime.starts_with("image/") {
        Some(ContentPart::Image { mime_type: mime, data })
    } else if mime.starts_with("audio/") {
        Some(ContentPart::Audio { mime_type: mime, data })
    } else if mime.starts_with("video/") {
        Some(ContentPart::Video { mime_type: mime, data })
    } else {
        None
    }
}

#[inline(never)]
pub(super) async fn dispatch_transcribe_vault_document(firm_id: i64, document_id: i64) {
    let _ = laravel::queue::dispatch(crate::jobs::TranscribeVaultDocument { firm_id, document_id }).await;
}

/// Transcribes or OCRs an active, unsealed Vault document via `LlmProvider` when the AI gate is on (#57).
/// Sealed-case files are never decrypted or sent to the provider.
#[inline(never)]
pub async fn transcribe_vault_document(
    firm_id: i64,
    document_id: i64,
    provider: &dyn LlmProvider,
) -> laravel::Result<bool> {
    let config = laravel::config();
    if !is_ai_enabled(config.section::<Gemini>(), firm_id).await {
        return Ok(false);
    }

    let Some(doc) = VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(document_id))
        .first()
        .await?
    else {
        return Ok(false);
    };

    if doc.deleted_at.is_some()
        || doc.erased_at.is_some()
        || doc.confidentiality_level == crate::models::LEVEL_SIGILOSO
        || !is_transcribable_mime(&doc.mime_type)
    {
        return Ok(false);
    }

    if let Some(case_id) = doc.legal_case_id
        && is_case_sealed_or_missing(firm_id, case_id).await?
    {
        return Ok(false);
    }

    if doc
        .transcript_encrypted
        .as_ref()
        .is_some_and(|t| !t.as_str().trim().is_empty())
    {
        return Ok(true);
    }

    let bytes = vault::contents(&doc).await?;
    if extract::extract_text(&doc.mime_type, &bytes).is_some() {
        return Ok(false);
    }
    let Some(media_part) = content_part_for_bytes(&doc.mime_type, &bytes) else {
        return Ok(false);
    };

    let Some(firm) = crate::models::Firm::find(firm_id).await? else {
        return Ok(false);
    };
    let firm_settings = FirmRoutingSettings::from_firm(&firm);
    let usage = FirmMonthlyUsage::load(firm_id).await?;
    let routing_features = RoutingFeatures {
        estimated_input_chars: bytes.len(),
        has_attachments: true,
        is_read_only: true,
        ..Default::default()
    };
    let Ok(decision) = agent_routing::select(&RoutingPurpose::Transcricao, &routing_features, &firm_settings, &usage)
    else {
        return Ok(false);
    };

    let instruction = "Transcreva ou extraia fielmente todo o texto ou fala deste arquivo em português (pt-BR).";
    let request = CompletionRequest {
        tier: decision.tier,
        turns: vec![
            AgentTurn::Message(AgentMessage::text(
                MessageRole::System,
                "Você realiza OCR e transcrição literal para indexação jurídica. Extraia apenas o conteúdo \
                 presente no arquivo em português (pt-BR), sem inventar fatos.",
            )),
            AgentTurn::Message(AgentMessage {
                role: MessageRole::User,
                content: instruction.to_string(),
                parts: vec![
                    ContentPart::Text {
                        text: instruction.to_string(),
                    },
                    media_part,
                ],
            }),
        ],
        tools: Vec::new(),
        options: CompletionOptions::default(),
    };

    let completion = provider.complete(&request).await.map_err(|_| laravel::abort(502))?;
    let call_tokens = completion.usage.as_ref().and_then(|u| u.total_tokens).unwrap_or(0);
    agent_routing::record_usage_event(
        firm_id,
        &RoutingPurpose::Transcricao,
        decision.tier,
        Some(&completion.model),
        call_tokens,
    )
    .await?;
    let transcript = completion.content.trim().to_string();
    if transcript.is_empty() {
        return Ok(false);
    }

    let encrypted = crypt::encrypt_string(&transcript)?;
    let model_name = completion.model;
    let updated = db::query!(
        "UPDATE vault_documents d
         SET transcript_encrypted = {encrypted},
             transcript_model = {model_name},
             transcribed_at = now(),
             updated_at = now()
         WHERE d.firm_id = {firm_id}
           AND d.id = {document_id}
           AND d.deleted_at IS NULL
           AND d.erased_at IS NULL
           AND (
               d.legal_case_id IS NULL
               OR EXISTS (
                   SELECT 1 FROM legal_cases c
                   WHERE c.firm_id = d.firm_id AND c.id = d.legal_case_id AND c.is_sealed = FALSE
               )
           )"
    )
    .update()
    .await?;

    Ok(updated == 1)
}

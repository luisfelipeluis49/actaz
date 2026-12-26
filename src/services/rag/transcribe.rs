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
    if is_excluded_from_index(firm_id, document_id, &doc).await? {
        purge_source(firm_id, SOURCE_VAULT_DOCUMENT, document_id).await?;
        return Ok(0);
    }

    let bytes = Box::pin(vault::contents(&doc)).await?;
    let Some(extracted) = extract_or_transcript(&doc, &bytes) else {
        purge_source(firm_id, SOURCE_VAULT_DOCUMENT, document_id).await?;
        if is_transcribable_mime(&doc.mime_type) {
            Box::pin(dispatch_transcribe_vault_document(firm_id, document_id)).await;
        }
        return Ok(0);
    };
    let full_text = format!("{}\n\n{extracted}", vault::title_or_number(&doc));
    let chunks = (SOURCE_VAULT_DOCUMENT, document_id, doc.legal_case_id);
    upsert_source_chunks(
        firm_id, chunks.0, chunks.1, chunks.2, &full_text, provider, model, dimensions,
    )
    .await
}

/// True when the document must not be indexed: deleted, erased, "sigiloso", an agent-run
/// attachment, or linked to a sealed or missing case.
async fn is_excluded_from_index(firm_id: i64, document_id: i64, doc: &VaultDocument) -> laravel::Result<bool> {
    if doc.deleted_at.is_some() || doc.erased_at.is_some() || doc.confidentiality_level == crate::models::LEVEL_SIGILOSO
    {
        return Ok(true);
    }
    let is_agent_run_attachment: bool = db::query!(
        "SELECT EXISTS(SELECT 1 FROM agent_run_attachments WHERE firm_id = {firm_id} AND vault_document_id = {document_id})"
    )
    .scalar()
    .await?
    .unwrap_or(false);
    if is_agent_run_attachment {
        return Ok(true);
    }
    match doc.legal_case_id {
        Some(case_id) => is_case_sealed_or_missing(firm_id, case_id).await,
        None => Ok(false),
    }
}

/// Extracted text, falling back to a non-empty stored transcript.
fn extract_or_transcript(doc: &VaultDocument, bytes: &[u8]) -> Option<String> {
    extract::extract_text(&doc.mime_type, bytes).or_else(|| {
        doc.transcript_encrypted
            .read("vault_documents", doc.id)
            .ok()
            .flatten()
            .map(|transcript| transcript.trim())
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    })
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
async fn dispatch_transcribe_vault_document(firm_id: i64, document_id: i64) {
    let _ = laravel::queue::dispatch(super::jobs::TranscribeVaultDocument { firm_id, document_id }).await;
}

/// Longer than the minute after which a job is stopped, so the lock never ends before its work.
pub const TRANSCRIPTION_LOCK: Duration = Duration::from_secs(120);

/// `transcribe_vault_document` for one worker at a time: a document can have two jobs, and each call to the model costs
/// money. `None` means that another worker is on it (ADR 0092).
pub async fn transcribe_vault_document_once(
    firm_id: i64,
    document_id: i64,
    provider: &dyn LlmProvider,
) -> laravel::Result<Option<bool>> {
    let name = format!("rag.transcribe_vault_document:{firm_id}:{document_id}");
    laravel::cache::lock(&name, TRANSCRIPTION_LOCK)?
        .get(async || Box::pin(transcribe_vault_document(firm_id, document_id, provider)).await)
        .await
}

/// Transcribes or OCRs an active, unsealed Vault document via `LlmProvider` when the AI gate is on (#57).
/// Sealed-case files are never decrypted or sent to the provider.
#[inline(never)]
pub async fn transcribe_vault_document(
    firm_id: i64,
    document_id: i64,
    provider: &dyn LlmProvider,
) -> laravel::Result<bool> {
    if !is_ai_enabled(laravel::config().section::<Gemini>(), firm_id).await {
        return Ok(false);
    }
    let Some(doc) = load_transcription_candidate(firm_id, document_id).await? else {
        return Ok(false);
    };
    if has_transcript(&doc) {
        return Ok(true);
    }
    let bytes = vault::contents(&doc).await?;
    if extract::extract_text(&doc.mime_type, &bytes).is_some() {
        return Ok(false);
    }
    let Some(media_part) = content_part_for_bytes(&doc.mime_type, &bytes) else {
        return Ok(false);
    };
    let Some(tier) = transcription_tier(firm_id, bytes.len()).await? else {
        return Ok(false);
    };

    let completion = provider
        .complete(&transcription_request(tier, media_part))
        .await
        .map_err(|_| laravel::abort(502))?;
    record_transcription_usage(firm_id, tier, &completion).await?;
    let transcript = completion.content.trim();
    if transcript.is_empty() {
        return Ok(false);
    }
    store_transcript(firm_id, document_id, transcript, &completion.model).await
}

async fn record_transcription_usage(
    firm_id: i64,
    tier: ModelTier,
    completion: &crate::services::agents::AgentCompletion,
) -> laravel::Result<()> {
    let call_tokens = completion.usage.as_ref().and_then(|u| u.total_tokens).unwrap_or(0);
    agent_routing::record_usage_event(
        firm_id,
        &RoutingPurpose::Transcricao,
        tier,
        Some(&completion.model),
        call_tokens,
    )
    .await
}

fn has_transcript(doc: &VaultDocument) -> bool {
    let transcript = doc.transcript_encrypted.read("vault_documents", doc.id);
    matches!(transcript, Ok(Some(text)) if !text.trim().is_empty())
}

async fn load_transcription_candidate(firm_id: i64, document_id: i64) -> laravel::Result<Option<VaultDocument>> {
    let doc = VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(document_id))
        .first()
        .await?;
    match doc {
        Some(doc) if is_transcription_candidate(firm_id, &doc).await? => Ok(Some(doc)),
        _ => Ok(None),
    }
}

async fn is_transcription_candidate(firm_id: i64, doc: &VaultDocument) -> laravel::Result<bool> {
    if doc.deleted_at.is_some()
        || doc.erased_at.is_some()
        || doc.confidentiality_level == crate::models::LEVEL_SIGILOSO
        || !is_transcribable_mime(&doc.mime_type)
    {
        return Ok(false);
    }
    match doc.legal_case_id {
        Some(case_id) => Ok(!is_case_sealed_or_missing(firm_id, case_id).await?),
        None => Ok(true),
    }
}

/// Routes the transcription call; `None` when the firm is missing or routing refuses.
async fn transcription_tier(firm_id: i64, input_chars: usize) -> laravel::Result<Option<ModelTier>> {
    let Some(firm) = crate::models::Firm::find(firm_id).await? else {
        return Ok(None);
    };
    let firm_settings = FirmRoutingSettings::from_firm(&firm);
    let usage = FirmMonthlyUsage::load(firm_id).await?;
    let routing_features = RoutingFeatures {
        estimated_input_chars: input_chars,
        has_attachments: true,
        is_read_only: true,
        ..Default::default()
    };
    Ok(
        agent_routing::select(&RoutingPurpose::Transcricao, &routing_features, &firm_settings, &usage)
            .ok()
            .map(|decision| decision.tier),
    )
}

/// The job is stopped after a minute; the document is read before the call and the transcript stored after it.
const TRANSCRIPTION_BUDGET: Duration = Duration::from_secs(45);

fn transcription_request(tier: ModelTier, media_part: ContentPart) -> CompletionRequest {
    let instruction = "Transcreva ou extraia fielmente todo o texto ou fala deste arquivo em português (pt-BR).";
    let user_turn = AgentMessage {
        role: MessageRole::User,
        content: instruction.to_string(),
        parts: vec![
            ContentPart::Text {
                text: instruction.to_string(),
            },
            media_part,
        ],
    };
    CompletionRequest {
        tier,
        turns: vec![
            AgentTurn::Message(AgentMessage::text(
                MessageRole::System,
                "Você realiza OCR e transcrição literal para indexação jurídica. Extraia apenas o conteúdo \
                 presente no arquivo em português (pt-BR), sem inventar fatos.",
            )),
            AgentTurn::Message(user_turn),
        ],
        tools: Vec::new(),
        options: CompletionOptions {
            budget: Some(TRANSCRIPTION_BUDGET),
            ..Default::default()
        },
    }
}

async fn store_transcript(firm_id: i64, document_id: i64, transcript: &str, model_name: &str) -> laravel::Result<bool> {
    let encrypted = crypt::encrypt_string(transcript)?;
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

pub mod chunk;
pub mod extract;

use std::sync::Arc;

use base64::Engine;
use laravel::crypt::{self, Encrypted};
use laravel::db::{self, AnyTransaction, FromRow};
use serde::Serialize;

use crate::config::services::Gemini;
use crate::models::firm_memory::{SCOPE_FIRM, STATUS_APPROVED};
use crate::models::rag_chunk::{SOURCE_FIRM_MEMORY, SOURCE_LEGAL_CASE, SOURCE_PUBLICATION, SOURCE_VAULT_DOCUMENT};
use crate::models::{
    FirmMemory, FirmMemoryPolicy, FirmUser, LegalCase, LegalCasePolicy, Publication, User, VaultDocument,
    VaultDocumentPolicy,
};
use crate::services::agent_routing::{self, FirmMonthlyUsage, FirmRoutingSettings, RoutingFeatures, RoutingPurpose};
use crate::services::agents::gemini::{GeminiProvider, GeminiTransport};
use crate::services::agents::{
    AgentMessage, AgentTurn, CompletionOptions, CompletionRequest, ContentPart, DEFAULT_EMBEDDING_DIMENSIONS,
    EmbeddingPurpose, EmbeddingRequest, LlmProvider, MessageRole, ModelTier,
};
use crate::services::vault;

pub const DEFAULT_SEARCH_LIMIT: usize = 10;
pub const MAX_SEARCH_LIMIT: usize = 50;

/// Checks whether ERP AI features (including RAG indexing and search) are enabled for a firm.
/// Uses the same effective predicate as the agent runtime (`GEMINI_API_KEY`, `GEMINI_PAID_SERVICES`,
/// and the firm's "IA no ERP" opt-in).
pub async fn is_ai_enabled(gemini: &Gemini, firm_id: i64) -> bool {
    if !gemini.is_configured() {
        return false;
    }
    let Ok(Some(firm)) = crate::models::Firm::find(firm_id).await else {
        return false;
    };
    crate::services::agent_runtime::effective_erp_ai_enabled(gemini, Some(&firm))
}

/// Builds a `GeminiProvider` from config and an explicit or environment-appropriate transport.
pub fn gemini_provider_from_env() -> Option<(GeminiProvider, String)> {
    let config = laravel::config();
    let gemini = config.section::<Gemini>();
    if !gemini.is_configured() {
        return None;
    }
    let api_key = gemini.api_key.clone()?;
    let transport: Arc<dyn GeminiTransport> = if config.app.env == laravel::config::app::Environment::Testing {
        Arc::new(crate::services::agents::gemini::NoNetworkGeminiTransport)
    } else {
        Arc::new(crate::services::agents::gemini::ReqwestGeminiTransport)
    };
    let model = gemini.embedding_model();
    let provider = GeminiProvider::with_transport(
        api_key,
        [gemini.fast_model(), gemini.balanced_model(), gemini.reasoning_model()],
        gemini.fallback_models(),
        model.clone(),
        transport,
    );
    Some((provider, model))
}

#[derive(Clone, Debug, Default)]
pub struct SearchFilters {
    pub legal_case_id: Option<i64>,
    pub source_types: Vec<String>,
    pub limit: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct SearchHit {
    pub chunk_id: i64,
    pub source_type: String,
    pub source_id: i64,
    pub chunk_index: i32,
    pub legal_case_id: Option<i64>,
    pub title: String,
    pub snippet: String,
    pub distance: f64,
}

#[derive(FromRow)]
struct RawChunkRow {
    id: i64,
    source_type: String,
    source_id: i64,
    chunk_index: i32,
    legal_case_id: Option<i64>,
    content_encrypted: Encrypted<String>,
    distance: f64,
}

/// Searches firm-scoped RAG chunks using `RETRIEVAL_QUERY`, pre-filtering in SQL and
/// re-checking visibility per hit in Rust (fail-closed). Never logs the query text.
pub async fn search(
    user: &User,
    firm_id: i64,
    provider: &dyn LlmProvider,
    model: &str,
    dimensions: u16,
    query: &str,
    filters: SearchFilters,
) -> laravel::Result<Vec<SearchHit>> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let config = laravel::config();
    if !is_ai_enabled(config.section::<Gemini>(), firm_id).await {
        return Ok(Vec::new());
    }
    if FirmUser::query()
        .filter(FirmUser::user_id.eq(user.id) & FirmUser::firm_id.eq(firm_id) & FirmUser::active.eq(true))
        .first()
        .await?
        .is_none()
    {
        return Ok(Vec::new());
    }

    let permitted_sources = permitted_source_types(user, firm_id).await?;
    let requested = if filters.source_types.is_empty() {
        vec![
            SOURCE_VAULT_DOCUMENT.to_string(),
            SOURCE_LEGAL_CASE.to_string(),
            SOURCE_PUBLICATION.to_string(),
            SOURCE_FIRM_MEMORY.to_string(),
        ]
    } else {
        filters.source_types
    };
    let allowed_sources: Vec<String> = requested
        .into_iter()
        .filter(|src| permitted_sources.iter().any(|allowed| allowed == src))
        .collect();
    if allowed_sources.is_empty() {
        return Ok(Vec::new());
    }
    let allowed_sources_csv = allowed_sources.join(",");

    let limit = if filters.limit == 0 {
        DEFAULT_SEARCH_LIMIT
    } else {
        filters.limit.min(MAX_SEARCH_LIMIT)
    };
    let fetch_limit = (limit * 3) as i64;

    let embedding = provider
        .embed(&EmbeddingRequest {
            text: query.to_string(),
            purpose: EmbeddingPurpose::Query,
            output_dimensions: dimensions,
        })
        .await
        .map_err(|_| laravel::abort(503))?;
    let _ = agent_routing::record_usage_event(
        firm_id,
        &RoutingPurpose::Outro,
        ModelTier::Fast,
        Some(&embedding.model),
        estimate_embedding_tokens(query),
    )
    .await;
    if embedding.values.len() != dimensions as usize {
        return Err(laravel::abort(500));
    }
    let normalized = chunk::normalize_l2(&embedding.values).map_err(|_| laravel::abort(500))?;
    let vec_literal = chunk::format_pgvector(&normalized);

    let dims = i32::from(dimensions);
    let legal_case_id = filters.legal_case_id;
    let user_id = user.id;
    let candidates: Vec<RawChunkRow> = Box::pin(db::transaction(async |tx| {
        tx.query(
            "SELECT rc.id, rc.source_type, rc.source_id, rc.chunk_index, rc.legal_case_id,
                    rc.content_encrypted, (rc.embedding <=> $1::vector)::float8 AS distance
             FROM rag_chunks rc
             WHERE rc.firm_id = $2
               AND rc.embedding_model = $3
               AND rc.embedding_dimensions = $4
               AND rc.source_type = ANY(string_to_array($5, ','))
               AND ($6::bigint IS NULL OR rc.legal_case_id = $6)
               AND (
                   rc.legal_case_id IS NULL
                   OR EXISTS (
                       SELECT 1 FROM legal_cases lc
                       WHERE lc.firm_id = rc.firm_id
                         AND lc.id = rc.legal_case_id
                         AND lc.is_sealed = FALSE
                   )
               )
               AND (
                   rc.source_type <> 'vault_document'
                   OR EXISTS (
                       SELECT 1 FROM vault_documents vd
                       WHERE vd.firm_id = rc.firm_id
                         AND vd.id = rc.source_id
                         AND vd.deleted_at IS NULL
                         AND vd.erased_at IS NULL
                         AND vd.confidentiality_level <> 'sigiloso'
                   )
               )
               AND (
                   rc.source_type <> 'firm_memory'
                   OR EXISTS (
                       SELECT 1 FROM firm_memories fm
                       WHERE fm.firm_id = rc.firm_id
                         AND fm.id = rc.source_id
                         AND fm.status = 'approved'
                         AND (fm.scope = 'firm' OR fm.user_id = $7)
                   )
               )
             ORDER BY rc.embedding <=> $1::vector ASC, rc.id ASC
             LIMIT $8",
        )
        .bind(&vec_literal)
        .bind(firm_id)
        .bind(model)
        .bind(dims)
        .bind(&allowed_sources_csv)
        .bind(legal_case_id)
        .bind(user_id)
        .bind(fetch_limit)
        .select_as()
        .await
    }))
    .await?;

    let mut hits = Vec::with_capacity(limit.min(candidates.len()));
    for row in candidates {
        if hits.len() >= limit {
            break;
        }
        let Some(title) = verify_hit_visibility(user, firm_id, &row).await? else {
            continue;
        };
        hits.push(SearchHit {
            chunk_id: row.id,
            source_type: row.source_type,
            source_id: row.source_id,
            chunk_index: row.chunk_index,
            legal_case_id: row.legal_case_id,
            title,
            snippet: row.content_encrypted.as_str().to_string(),
            distance: row.distance,
        });
    }

    Ok(hits)
}

async fn permitted_source_types(user: &User, firm_id: i64) -> laravel::Result<Vec<&'static str>> {
    let mut allowed = Vec::with_capacity(4);
    if VaultDocumentPolicy::view(user, &firm_id).await {
        allowed.push(SOURCE_VAULT_DOCUMENT);
    }
    if FirmUser::user_has_permission(user.id, firm_id, "law.cases.view").await? {
        allowed.push(SOURCE_LEGAL_CASE);
    }
    if FirmUser::user_has_permission(user.id, firm_id, "law.publications.view").await? {
        allowed.push(SOURCE_PUBLICATION);
    }
    if FirmMemoryPolicy::view_any(user, &firm_id).await {
        allowed.push(SOURCE_FIRM_MEMORY);
    }
    Ok(allowed)
}

async fn verify_hit_visibility(user: &User, firm_id: i64, row: &RawChunkRow) -> laravel::Result<Option<String>> {
    let linked_case = match row.legal_case_id {
        Some(case_id) => {
            let Some(case) = LegalCase::query()
                .filter(LegalCase::id.eq(case_id) & LegalCase::visible_to(user.id, firm_id))
                .first()
                .await?
            else {
                return Ok(None);
            };
            if case.is_sealed || !LegalCasePolicy::view(user, &case).await {
                return Ok(None);
            }
            Some(case)
        }
        None => None,
    };

    match row.source_type.as_str() {
        SOURCE_VAULT_DOCUMENT => {
            if !VaultDocumentPolicy::view(user, &firm_id).await {
                return Ok(None);
            }
            let Some(doc) = VaultDocument::query()
                .filter(
                    VaultDocument::firm_id.eq(firm_id)
                        & VaultDocument::id.eq(row.source_id)
                        & VaultDocument::deleted_at.is_null()
                        & VaultDocument::erased_at.is_null(),
                )
                .first()
                .await?
            else {
                return Ok(None);
            };
            if doc.legal_case_id != row.legal_case_id
                || doc.confidentiality_level == crate::models::LEVEL_SIGILOSO
                || !doc.is_visible_to(user).await?
            {
                return Ok(None);
            }
            Ok(Some(vault::title(&doc)?))
        }
        SOURCE_LEGAL_CASE => {
            let Some(case) = linked_case else {
                return Ok(None);
            };
            if case.id != row.source_id {
                return Ok(None);
            }
            Ok(Some(case.text().title))
        }
        SOURCE_PUBLICATION => {
            if !FirmUser::user_has_permission(user.id, firm_id, "law.publications.view").await? {
                return Ok(None);
            }
            let Some(pub_row) = Publication::query()
                .filter(Publication::firm_id.eq(firm_id) & Publication::id.eq(row.source_id))
                .first()
                .await?
            else {
                return Ok(None);
            };
            if pub_row.status == "discarded" || pub_row.legal_case_id != row.legal_case_id {
                return Ok(None);
            }
            Ok(Some(
                pub_row
                    .case_number
                    .unwrap_or_else(|| format!("Publicação #{}", pub_row.id)),
            ))
        }
        SOURCE_FIRM_MEMORY => {
            if !FirmMemoryPolicy::view_any(user, &firm_id).await {
                return Ok(None);
            }
            let Some(memory) = FirmMemory::query()
                .filter(
                    FirmMemory::firm_id.eq(firm_id)
                        & FirmMemory::id.eq(row.source_id)
                        & FirmMemory::status.eq(STATUS_APPROVED),
                )
                .first()
                .await?
            else {
                return Ok(None);
            };
            if !memory.is_visible_to(user.id) || memory.legal_case_id != row.legal_case_id {
                return Ok(None);
            }
            Ok(Some(memory.title_encrypted.as_str().to_string()))
        }
        _ => Ok(None),
    }
}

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
async fn dispatch_transcribe_vault_document(firm_id: i64, document_id: i64) {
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

/// Indexes an unsealed legal case's description and metadata.
pub async fn index_legal_case(
    firm_id: i64,
    case_id: i64,
    provider: &dyn LlmProvider,
    model: &str,
    dimensions: u16,
) -> laravel::Result<usize> {
    let Some(case) = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.eq(case_id))
        .first()
        .await?
    else {
        purge_case(firm_id, case_id).await?;
        return Ok(0);
    };

    if case.is_sealed {
        purge_case(firm_id, case_id).await?;
        return Ok(0);
    }

    let text = case.text();
    let mut parts = vec![text.title];
    if let Some(subject) = text.subject.filter(|s| !s.trim().is_empty()) {
        parts.push(subject);
    }
    if let Some(opposing) = text.opposing_party.filter(|s| !s.trim().is_empty()) {
        parts.push(opposing);
    }
    if let Some(description) = text.description.filter(|s| !s.trim().is_empty()) {
        parts.push(description);
    }
    let full_text = parts.join("\n\n");

    upsert_source_chunks(
        firm_id,
        SOURCE_LEGAL_CASE,
        case_id,
        Some(case_id),
        &full_text,
        provider,
        model,
        dimensions,
    )
    .await
}

/// Indexes an active publication if not linked to a sealed case.
pub async fn index_publication(
    firm_id: i64,
    publication_id: i64,
    provider: &dyn LlmProvider,
    model: &str,
    dimensions: u16,
) -> laravel::Result<usize> {
    let Some(pub_row) = Publication::query()
        .filter(Publication::firm_id.eq(firm_id) & Publication::id.eq(publication_id))
        .first()
        .await?
    else {
        purge_source(firm_id, SOURCE_PUBLICATION, publication_id).await?;
        return Ok(0);
    };

    if pub_row.status == "discarded" {
        purge_source(firm_id, SOURCE_PUBLICATION, publication_id).await?;
        return Ok(0);
    }

    if let Some(case_id) = pub_row.legal_case_id
        && is_case_sealed_or_missing(firm_id, case_id).await?
    {
        purge_source(firm_id, SOURCE_PUBLICATION, publication_id).await?;
        return Ok(0);
    }

    let content = pub_row.content();
    if content.raw_text.trim().is_empty() {
        purge_source(firm_id, SOURCE_PUBLICATION, publication_id).await?;
        return Ok(0);
    }

    upsert_source_chunks(
        firm_id,
        SOURCE_PUBLICATION,
        publication_id,
        pub_row.legal_case_id,
        &content.raw_text,
        provider,
        model,
        dimensions,
    )
    .await
}

/// Indexes an approved firm-memory entry.
pub async fn index_firm_memory(
    firm_id: i64,
    memory_id: i64,
    provider: &dyn LlmProvider,
    model: &str,
    dimensions: u16,
) -> laravel::Result<usize> {
    let Some(memory) = FirmMemory::query()
        .filter(FirmMemory::firm_id.eq(firm_id) & FirmMemory::id.eq(memory_id))
        .first()
        .await?
    else {
        purge_source(firm_id, SOURCE_FIRM_MEMORY, memory_id).await?;
        return Ok(0);
    };

    if memory.status != STATUS_APPROVED {
        purge_source(firm_id, SOURCE_FIRM_MEMORY, memory_id).await?;
        return Ok(0);
    }

    if let Some(case_id) = memory.legal_case_id
        && is_case_sealed_or_missing(firm_id, case_id).await?
    {
        purge_source(firm_id, SOURCE_FIRM_MEMORY, memory_id).await?;
        return Ok(0);
    }

    let full_text = format!(
        "{}\n\n{}",
        memory.title_encrypted.as_str(),
        memory.content_encrypted.as_str()
    );
    upsert_source_chunks(
        firm_id,
        SOURCE_FIRM_MEMORY,
        memory_id,
        memory.legal_case_id,
        &full_text,
        provider,
        model,
        dimensions,
    )
    .await
}

async fn is_case_sealed_or_missing(firm_id: i64, case_id: i64) -> laravel::Result<bool> {
    let sealed: Option<bool> =
        db::query!("SELECT is_sealed FROM legal_cases WHERE firm_id = {firm_id} AND id = {case_id}")
            .scalar()
            .await?;
    Ok(sealed != Some(false))
}

async fn is_case_sealed_or_missing_in(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    case_id: i64,
) -> laravel::Result<bool> {
    let sealed: Option<bool> = tx
        .query("SELECT is_sealed FROM legal_cases WHERE firm_id = $1 AND id = $2")
        .bind(firm_id)
        .bind(case_id)
        .scalar()
        .await?;
    Ok(sealed != Some(false))
}

fn estimate_embedding_tokens(text: &str) -> u64 {
    (text.chars().count() as u64).div_ceil(4).max(1)
}

#[derive(FromRow)]
struct ExistingChunkMeta {
    content_hash: String,
    embedding_model: String,
    embedding_dimensions: i32,
}

#[allow(clippy::too_many_arguments)]
async fn upsert_source_chunks(
    firm_id: i64,
    source_type: &str,
    source_id: i64,
    legal_case_id: Option<i64>,
    full_text: &str,
    provider: &dyn LlmProvider,
    model: &str,
    dimensions: u16,
) -> laravel::Result<usize> {
    let chunks = chunk::chunk_text(full_text);
    if chunks.is_empty() {
        purge_source(firm_id, source_type, source_id).await?;
        return Ok(0);
    }

    let content_hash = chunk::content_sha256(full_text);
    let existing: Vec<ExistingChunkMeta> = db::query!(
        "SELECT content_hash, embedding_model, embedding_dimensions
         FROM rag_chunks
         WHERE firm_id = {firm_id} AND source_type = {source_type} AND source_id = {source_id}"
    )
    .select_as()
    .await?;

    if existing.len() == chunks.len()
        && existing.iter().all(|row| {
            row.content_hash == content_hash
                && row.embedding_model == model
                && row.embedding_dimensions == i32::from(dimensions)
        })
    {
        return Ok(0);
    }

    let mut prepared = Vec::with_capacity(chunks.len());
    for (idx, chunk_text) in chunks.into_iter().enumerate() {
        let embedding = provider
            .embed(&EmbeddingRequest {
                text: chunk_text.clone(),
                purpose: EmbeddingPurpose::Document,
                output_dimensions: dimensions,
            })
            .await
            .map_err(|_| laravel::abort(503))?;
        let _ = agent_routing::record_usage_event(
            firm_id,
            &RoutingPurpose::Outro,
            ModelTier::Fast,
            Some(&embedding.model),
            estimate_embedding_tokens(&chunk_text),
        )
        .await;
        if embedding.values.len() != dimensions as usize {
            return Err(laravel::abort(500));
        }
        let normalized = chunk::normalize_l2(&embedding.values).map_err(|_| laravel::abort(500))?;
        let vec_literal = chunk::format_pgvector(&normalized);
        let encrypted = crypt::encrypt_string(&chunk_text)?;
        prepared.push((idx as i32, encrypted, vec_literal));
    }

    let count = prepared.len();
    let dims = i32::from(dimensions);
    let source_type_owned = source_type.to_string();
    let model_owned = model.to_string();

    let inserted = Box::pin(db::transaction(async |tx| {
        if let Some(case_id) = legal_case_id
            && is_case_sealed_or_missing_in(tx, firm_id, case_id).await?
        {
            purge_case_in(tx, firm_id, case_id).await?;
            return Ok(0);
        }
        purge_source_in(tx, firm_id, &source_type_owned, source_id).await?;
        for (chunk_index, content_encrypted, vec_literal) in prepared {
            tx.query(
                "INSERT INTO rag_chunks (
                    firm_id, source_type, source_id, chunk_index, legal_case_id,
                    embedding_model, embedding_dimensions, content_hash, content_encrypted, embedding
                 ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10::vector)",
            )
            .bind(firm_id)
            .bind(&source_type_owned)
            .bind(source_id)
            .bind(chunk_index)
            .bind(legal_case_id)
            .bind(&model_owned)
            .bind(dims)
            .bind(&content_hash)
            .bind(content_encrypted)
            .bind(vec_literal)
            .insert()
            .await?;
        }
        Ok(count)
    }))
    .await?;

    Ok(inserted)
}

pub async fn purge_source_in(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    source_type: &str,
    source_id: i64,
) -> laravel::Result<u64> {
    tx.query("DELETE FROM rag_chunks WHERE firm_id = $1 AND source_type = $2 AND source_id = $3")
        .bind(firm_id)
        .bind(source_type)
        .bind(source_id)
        .delete()
        .await
}

pub async fn purge_source(firm_id: i64, source_type: &str, source_id: i64) -> laravel::Result<u64> {
    db::query!(
        "DELETE FROM rag_chunks WHERE firm_id = {firm_id} AND source_type = {source_type} AND source_id = {source_id}"
    )
    .delete()
    .await
}

/// Purges all chunks for a case and any Vault documents, publications, or firm memories
/// linked to that case, and clears any stored Vault transcripts for that case.
pub async fn purge_case_in(tx: &mut AnyTransaction<'_>, firm_id: i64, legal_case_id: i64) -> laravel::Result<u64> {
    tx.query(
        "UPDATE vault_documents
         SET transcript_encrypted = NULL, transcript_model = NULL, transcribed_at = NULL
         WHERE firm_id = $1 AND legal_case_id = $2 AND transcript_encrypted IS NOT NULL",
    )
    .bind(firm_id)
    .bind(legal_case_id)
    .update()
    .await?;
    let deleted_chunks = tx
        .query(
            "DELETE FROM rag_chunks
             WHERE firm_id = $1
               AND (
                   legal_case_id = $2
                   OR (source_type = 'legal_case' AND source_id = $2)
                   OR (source_type = 'firm_memory' AND source_id IN (
                       SELECT id FROM firm_memories WHERE firm_id = $1 AND legal_case_id = $2
                   ))
               )",
        )
        .bind(firm_id)
        .bind(legal_case_id)
        .delete()
        .await?;
    tx.query("DELETE FROM firm_memories WHERE firm_id = $1 AND legal_case_id = $2")
        .bind(firm_id)
        .bind(legal_case_id)
        .delete()
        .await?;
    Ok(deleted_chunks)
}

pub fn purge_case(
    firm_id: i64,
    legal_case_id: i64,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = laravel::Result<u64>> + Send>> {
    Box::pin(async move {
        db::query!(
            "UPDATE vault_documents
             SET transcript_encrypted = NULL, transcript_model = NULL, transcribed_at = NULL
             WHERE firm_id = {firm_id} AND legal_case_id = {legal_case_id} AND transcript_encrypted IS NOT NULL"
        )
        .update()
        .await?;
        let deleted_chunks = db::query!(
            "DELETE FROM rag_chunks
             WHERE firm_id = {firm_id}
               AND (
                   legal_case_id = {legal_case_id}
                   OR (source_type = 'legal_case' AND source_id = {legal_case_id})
                   OR (source_type = 'firm_memory' AND source_id IN (
                       SELECT id FROM firm_memories WHERE firm_id = {firm_id} AND legal_case_id = {legal_case_id}
                   ))
               )"
        )
        .delete()
        .await?;
        db::query!("DELETE FROM firm_memories WHERE firm_id = {firm_id} AND legal_case_id = {legal_case_id}")
            .delete()
            .await?;
        Ok(deleted_chunks)
    })
}

pub async fn purge_firm_in(tx: &mut AnyTransaction<'_>, firm_id: i64) -> laravel::Result<u64> {
    tx.query(
        "UPDATE vault_documents
         SET transcript_encrypted = NULL, transcript_model = NULL, transcribed_at = NULL
         WHERE firm_id = $1 AND transcript_encrypted IS NOT NULL",
    )
    .bind(firm_id)
    .update()
    .await?;
    tx.query("DELETE FROM rag_chunks WHERE firm_id = $1")
        .bind(firm_id)
        .delete()
        .await
}

pub async fn purge_firm(firm_id: i64) -> laravel::Result<u64> {
    db::query!(
        "UPDATE vault_documents
         SET transcript_encrypted = NULL, transcript_model = NULL, transcribed_at = NULL
         WHERE firm_id = {firm_id} AND transcript_encrypted IS NOT NULL"
    )
    .update()
    .await?;
    db::query!("DELETE FROM rag_chunks WHERE firm_id = {firm_id}")
        .delete()
        .await
}

#[derive(FromRow)]
struct EncryptedContentRow {
    id: i64,
    firm_id: i64,
    content_encrypted: Encrypted<String>,
}

#[derive(FromRow)]
struct EncryptedFirmMemoryRow {
    id: i64,
    firm_id: i64,
    title_encrypted: Encrypted<String>,
    content_encrypted: Encrypted<String>,
}

/// Re-encrypts `rag_chunks.content_encrypted` and `firm_memories` (`title_encrypted`, `content_encrypted`) after `APP_KEY` rotation.
pub async fn rotate_encrypted_fields() -> laravel::Result<(u64, u64)> {
    let chunks_rotated = rotate_table(
        "SELECT id, firm_id, content_encrypted FROM rag_chunks WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
        "UPDATE rag_chunks SET content_encrypted = $1 WHERE firm_id = $2 AND id = $3",
    )
    .await?;
    let memories_rotated = rotate_firm_memories().await?;
    Ok((chunks_rotated, memories_rotated))
}

async fn rotate_firm_memories() -> laravel::Result<u64> {
    let mut total = 0_u64;
    let mut last_id = 0_i64;
    loop {
        let batch_rotated = Box::pin(db::transaction(async |tx| {
            let rows: Vec<EncryptedFirmMemoryRow> = tx
                .query(
                    "SELECT id, firm_id, title_encrypted, content_encrypted
                     FROM firm_memories WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
                )
                .bind(last_id)
                .select_as()
                .await?;
            if rows.is_empty() {
                return Ok((None, 0_u64));
            }
            let mut max_id = last_id;
            let mut rotated = 0_u64;
            for row in rows {
                max_id = row.id;
                let new_title = if row.title_encrypted.uses_previous_key() {
                    Some(crypt::encrypt_string(row.title_encrypted.as_str())?)
                } else {
                    None
                };
                let new_content = if row.content_encrypted.uses_previous_key() {
                    Some(crypt::encrypt_string(row.content_encrypted.as_str())?)
                } else {
                    None
                };
                if new_title.is_some() || new_content.is_some() {
                    tx.query(
                        "UPDATE firm_memories
                         SET title_encrypted = COALESCE($1, title_encrypted),
                             content_encrypted = COALESCE($2, content_encrypted)
                         WHERE firm_id = $3 AND id = $4",
                    )
                    .bind(new_title)
                    .bind(new_content)
                    .bind(row.firm_id)
                    .bind(row.id)
                    .update()
                    .await?;
                    rotated += 1;
                }
            }
            Ok((Some(max_id), rotated))
        }))
        .await?;

        total += batch_rotated.1;
        match batch_rotated.0 {
            Some(next_id) => last_id = next_id,
            None => break,
        }
    }

    Ok(total)
}

async fn rotate_table(select_sql: &'static str, update_sql: &'static str) -> laravel::Result<u64> {
    let mut total = 0_u64;
    let mut last_id = 0_i64;
    loop {
        let batch_rotated = Box::pin(db::transaction(async |tx| {
            let rows: Vec<EncryptedContentRow> = tx.query(select_sql).bind(last_id).select_as().await?;
            if rows.is_empty() {
                return Ok((None, 0_u64));
            }
            let mut max_id = last_id;
            let mut rotated = 0_u64;
            for row in rows {
                max_id = row.id;
                if row.content_encrypted.uses_previous_key() {
                    let reencrypted = crypt::encrypt_string(row.content_encrypted.as_str())?;
                    tx.query(update_sql)
                        .bind(reencrypted)
                        .bind(row.firm_id)
                        .bind(row.id)
                        .update()
                        .await?;
                    rotated += 1;
                }
            }
            Ok((Some(max_id), rotated))
        }))
        .await?;

        total += batch_rotated.1;
        match batch_rotated.0 {
            Some(next_id) => last_id = next_id,
            None => break,
        }
    }

    Ok(total)
}

pub fn default_dimensions() -> u16 {
    DEFAULT_EMBEDDING_DIMENSIONS
}

pub fn is_valid_scope(scope: &str) -> bool {
    matches!(scope, SCOPE_FIRM | crate::models::firm_memory::SCOPE_PERSONAL)
}

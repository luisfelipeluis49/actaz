use super::*;

/// Removes the source's chunks and reports that nothing was indexed.
async fn purge_nothing(firm_id: i64, source_type: &str, source_id: i64) -> laravel::Result<usize> {
    purge_source(firm_id, source_type, source_id).await?;
    Ok(0)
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

    let full_text = case_index_text(&case);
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

/// Title, subject, opposing party and description of an unsealed case, as one indexable text.
fn case_index_text(case: &LegalCase) -> String {
    let text = case.text();
    let mut parts = vec![text.title];
    parts.extend(
        [text.subject, text.opposing_party, text.description]
            .into_iter()
            .flatten()
            .filter(|s| !s.trim().is_empty()),
    );
    parts.join("\n\n")
}

/// Indexes an active publication if not linked to a sealed case.
pub async fn index_publication(
    firm_id: i64,
    publication_id: i64,
    provider: &dyn LlmProvider,
    model: &str,
    dimensions: u16,
) -> laravel::Result<usize> {
    let pub_row = Publication::query()
        .filter(Publication::firm_id.eq(firm_id) & Publication::id.eq(publication_id))
        .first()
        .await?
        .filter(|row| row.status != "discarded");
    let Some(pub_row) = pub_row else {
        return purge_nothing(firm_id, SOURCE_PUBLICATION, publication_id).await;
    };
    if is_linked_case_sealed(firm_id, pub_row.legal_case_id).await? {
        return purge_nothing(firm_id, SOURCE_PUBLICATION, publication_id).await;
    }
    // A text that no key opens is of a sealed case: nothing of it is indexed.
    let content = pub_row.content().unwrap_or_default();
    if content.raw_text.trim().is_empty() {
        return purge_nothing(firm_id, SOURCE_PUBLICATION, publication_id).await;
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
    let memory = FirmMemory::query()
        .filter(FirmMemory::firm_id.eq(firm_id) & FirmMemory::id.eq(memory_id))
        .first()
        .await?
        .filter(|memory| memory.status == STATUS_APPROVED);
    let Some(memory) = memory else {
        return purge_nothing(firm_id, SOURCE_FIRM_MEMORY, memory_id).await;
    };
    if is_linked_case_sealed(firm_id, memory.legal_case_id).await? {
        return purge_nothing(firm_id, SOURCE_FIRM_MEMORY, memory_id).await;
    }
    // Half of an entry could mislead who reads the answer: an entry with a damaged text is not indexed (#519).
    let (Ok(Some(title)), Ok(Some(content))) = (
        memory.title_encrypted.read("firm_memories", memory_id),
        memory.content_encrypted.read("firm_memories", memory_id),
    ) else {
        return purge_nothing(firm_id, SOURCE_FIRM_MEMORY, memory_id).await;
    };
    let full_text = format!("{title}\n\n{content}");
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

/// True when the optional linked case is sealed or missing.
async fn is_linked_case_sealed(firm_id: i64, case_id: Option<i64>) -> laravel::Result<bool> {
    match case_id {
        Some(case_id) => is_case_sealed_or_missing(firm_id, case_id).await,
        None => Ok(false),
    }
}

pub(super) async fn is_case_sealed_or_missing(firm_id: i64, case_id: i64) -> laravel::Result<bool> {
    let sealed: Option<bool> =
        db::query!("SELECT is_sealed FROM legal_cases WHERE firm_id = {firm_id} AND id = {case_id}")
            .scalar()
            .await?;
    Ok(sealed != Some(false))
}

async fn is_case_sealed_or_missing_in(tx: &mut Transaction<'_>, firm_id: i64, case_id: i64) -> laravel::Result<bool> {
    let sealed: Option<bool> = tx
        .query("SELECT is_sealed FROM legal_cases WHERE firm_id = $1 AND id = $2")
        .bind(firm_id)
        .bind(case_id)
        .scalar()
        .await?;
    Ok(sealed != Some(false))
}

pub(super) fn estimate_embedding_tokens(text: &str) -> u64 {
    (text.chars().count() as u64).div_ceil(4).max(1)
}

#[derive(FromRow)]
struct ExistingChunkMeta {
    pub(super) content_hash: String,
    pub(super) embedding_model: String,
    pub(super) embedding_dimensions: i32,
}

/// Embeds `text` and returns its L2-normalised pgvector literal, recording usage.
pub(super) async fn embed_vector_literal(
    provider: &dyn LlmProvider,
    firm_id: i64,
    dimensions: u16,
    text: &str,
    purpose: EmbeddingPurpose,
) -> laravel::Result<String> {
    let embedding = provider
        .embed(&EmbeddingRequest {
            text: text.to_string(),
            purpose,
            output_dimensions: dimensions,
        })
        .await
        .map_err(|_| laravel::abort(503))?;
    let _ = agent_routing::record_usage_event(
        firm_id,
        &RoutingPurpose::Outro,
        ModelTier::Fast,
        Some(&embedding.model),
        estimate_embedding_tokens(text),
    )
    .await;
    if embedding.values.len() != dimensions as usize {
        return Err(laravel::abort(500));
    }
    let normalized = chunk::normalize_l2(&embedding.values).map_err(|_| laravel::abort(500))?;
    Ok(chunk::format_pgvector(&normalized))
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn upsert_source_chunks(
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
        return purge_nothing(firm_id, source_type, source_id).await;
    }
    let target = ChunkTarget {
        firm_id,
        source_type: source_type.to_string(),
        source_id,
        legal_case_id,
        model: model.to_string(),
        dims: i32::from(dimensions),
        content_hash: chunk::content_sha256(full_text),
    };
    if chunks_unchanged(&target, chunks.len()).await? {
        return Ok(0);
    }
    let prepared = embed_chunks(provider, firm_id, dimensions, chunks).await?;
    Box::pin(replace_chunks(target, prepared)).await
}

/// Embeds and encrypts each chunk: `(chunk_index, encrypted text, pgvector literal)`.
async fn embed_chunks(
    provider: &dyn LlmProvider,
    firm_id: i64,
    dimensions: u16,
    chunks: Vec<String>,
) -> laravel::Result<Vec<(i32, String, String)>> {
    let mut prepared = Vec::with_capacity(chunks.len());
    for (idx, chunk_text) in chunks.into_iter().enumerate() {
        let vec_literal =
            embed_vector_literal(provider, firm_id, dimensions, &chunk_text, EmbeddingPurpose::Document).await?;
        let encrypted = crypt::encrypt_string(&chunk_text)?;
        prepared.push((idx as i32, encrypted, vec_literal));
    }
    Ok(prepared)
}

/// True when the stored chunks already match the new content, model and dimensions.
async fn chunks_unchanged(target: &ChunkTarget, chunk_count: usize) -> laravel::Result<bool> {
    let (firm_id, source_type, source_id) = (target.firm_id, target.source_type.as_str(), target.source_id);
    let existing: Vec<ExistingChunkMeta> = db::query!(
        "SELECT content_hash, embedding_model, embedding_dimensions
         FROM rag_chunks
         WHERE firm_id = {firm_id} AND source_type = {source_type} AND source_id = {source_id}"
    )
    .select_as()
    .await?;
    Ok(existing.len() == chunk_count
        && existing.iter().all(|row| {
            row.content_hash == target.content_hash
                && row.embedding_model == target.model
                && row.embedding_dimensions == target.dims
        }))
}

struct ChunkTarget {
    firm_id: i64,
    source_type: String,
    source_id: i64,
    legal_case_id: Option<i64>,
    model: String,
    dims: i32,
    content_hash: String,
}

/// Replaces the source's chunks in one transaction (purging the case when it became sealed).
async fn replace_chunks(target: ChunkTarget, prepared: Vec<(i32, String, String)>) -> laravel::Result<usize> {
    let count = prepared.len();
    let t = &target;
    db::transaction(async |tx| {
        if let Some(case_id) = t.legal_case_id
            && is_case_sealed_or_missing_in(tx, t.firm_id, case_id).await?
        {
            purge_case_in(tx, t.firm_id, case_id).await?;
            return Ok(0);
        }
        purge_source_in(tx, t.firm_id, &t.source_type, t.source_id).await?;
        for (chunk_index, content_encrypted, vec_literal) in prepared {
            insert_chunk(tx, t, chunk_index, content_encrypted, vec_literal).await?;
        }
        Ok(count)
    })
    .await
}

async fn insert_chunk(
    tx: &mut Transaction<'_>,
    t: &ChunkTarget,
    chunk_index: i32,
    content_encrypted: String,
    vec_literal: String,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO rag_chunks (
            firm_id, source_type, source_id, chunk_index, legal_case_id,
            embedding_model, embedding_dimensions, content_hash, content_encrypted, embedding
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10::vector)",
    )
    .bind(t.firm_id)
    .bind(&t.source_type)
    .bind(t.source_id)
    .bind(chunk_index)
    .bind(t.legal_case_id)
    .bind(&t.model)
    .bind(t.dims)
    .bind(&t.content_hash)
    .bind(content_encrypted)
    .bind(vec_literal)
    .insert()
    .await?;
    Ok(())
}

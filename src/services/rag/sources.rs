use super::*;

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

pub(super) async fn is_case_sealed_or_missing(firm_id: i64, case_id: i64) -> laravel::Result<bool> {
    let sealed: Option<bool> =
        db::query!("SELECT is_sealed FROM legal_cases WHERE firm_id = {firm_id} AND id = {case_id}")
            .scalar()
            .await?;
    Ok(sealed != Some(false))
}

pub(super) async fn is_case_sealed_or_missing_in(
    tx: &mut Transaction<'_>,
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

pub(super) fn estimate_embedding_tokens(text: &str) -> u64 {
    (text.chars().count() as u64).div_ceil(4).max(1)
}

#[derive(FromRow)]
pub(super) struct ExistingChunkMeta {
    pub(super) content_hash: String,
    pub(super) embedding_model: String,
    pub(super) embedding_dimensions: i32,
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

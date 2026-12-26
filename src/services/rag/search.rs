use super::*;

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
    if query.trim().is_empty() || !is_ai_enabled(laravel::config().section::<Gemini>(), firm_id).await {
        return Ok(Vec::new());
    }
    if !is_active_member(user.id, firm_id).await? {
        return Ok(Vec::new());
    }
    let allowed_sources = allowed_source_types(user, firm_id, filters.source_types).await?;
    if allowed_sources.is_empty() {
        return Ok(Vec::new());
    }
    let limit = if filters.limit == 0 {
        DEFAULT_SEARCH_LIMIT
    } else {
        filters.limit.min(MAX_SEARCH_LIMIT)
    };
    let vec_literal = embed_vector_literal(provider, firm_id, dimensions, query, EmbeddingPurpose::Query).await?;
    let candidates = fetch_candidates(CandidateParams {
        vec_literal,
        firm_id,
        model: model.to_string(),
        dims: i32::from(dimensions),
        sources_csv: allowed_sources.join(","),
        legal_case_id: filters.legal_case_id,
        user_id: user.id,
        fetch_limit: (limit * 3) as i64,
    })
    .await?;
    visible_hits(user, firm_id, candidates, limit).await
}

const LEXICAL_BATCH_SIZE: i64 = 200;
const LEXICAL_MAX_SCAN: usize = 2000;

/// Lexical-only search over firm-scoped RAG chunks without calling any LLM/embedding provider (#397 MCP).
/// Paginates by `rc.id < cursor` up to `LEXICAL_MAX_SCAN` chunks, applying the exact same SQL sealed-case /
/// confidentiality pre-filters and fail-closed Rust visibility check.
pub async fn search_lexical(
    user: &User,
    firm_id: i64,
    query: &str,
    filters: SearchFilters,
) -> laravel::Result<Vec<SearchHit>> {
    let tokens = lexical_tokens(query);
    if tokens.is_empty() || !is_active_member(user.id, firm_id).await? {
        return Ok(Vec::new());
    }
    let allowed_sources = allowed_source_types(user, firm_id, filters.source_types).await?;
    if allowed_sources.is_empty() {
        return Ok(Vec::new());
    }
    let limit = if filters.limit == 0 {
        DEFAULT_SEARCH_LIMIT
    } else {
        filters.limit.min(MAX_SEARCH_LIMIT)
    };
    scan_lexical_batches(
        user,
        firm_id,
        &allowed_sources.join(","),
        filters.legal_case_id,
        &tokens,
        limit,
    )
    .await
}

async fn scan_lexical_batches(
    user: &User,
    firm_id: i64,
    sources_csv: &str,
    legal_case_id: Option<i64>,
    tokens: &[String],
    limit: usize,
) -> laravel::Result<Vec<SearchHit>> {
    let mut hits = Vec::with_capacity(limit);
    let mut cursor: Option<i64> = None;
    let mut scanned = 0usize;
    while hits.len() < limit && scanned < LEXICAL_MAX_SCAN {
        let batch = fetch_lexical_candidates(firm_id, sources_csv, legal_case_id, user.id, cursor).await?;
        let batch_len = batch.len();
        cursor = batch.last().map(|row| row.id);
        scanned += batch_len;
        append_lexical_hits(user, firm_id, batch, tokens, limit, &mut hits).await?;
        if batch_len < LEXICAL_BATCH_SIZE as usize {
            break;
        }
    }
    Ok(hits)
}

fn lexical_tokens(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(|part| part.trim().to_lowercase())
        .filter(|part| !part.is_empty())
        .collect()
}

const LEXICAL_CANDIDATES_SQL: &str = "SELECT rc.id, rc.source_type, rc.source_id, rc.chunk_index, rc.legal_case_id,
                    rc.content_encrypted, 0.0::float8 AS distance
             FROM rag_chunks rc
             WHERE rc.firm_id = $1
               AND rc.source_type = ANY(string_to_array($2, ','))
               AND ($3::bigint IS NULL OR rc.legal_case_id = $3)
               AND ($5::bigint IS NULL OR rc.id < $5)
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
                         AND (fm.scope = 'firm' OR fm.user_id = $4)
                   )
               )
             ORDER BY rc.id DESC
             LIMIT $6";

async fn fetch_lexical_candidates(
    firm_id: i64,
    sources_csv: &str,
    legal_case_id: Option<i64>,
    user_id: i64,
    cursor: Option<i64>,
) -> laravel::Result<Vec<RawChunkRow>> {
    Box::pin(db::transaction(async |tx| {
        tx.query(LEXICAL_CANDIDATES_SQL)
            .bind(firm_id)
            .bind(sources_csv)
            .bind(legal_case_id)
            .bind(user_id)
            .bind(cursor)
            .bind(LEXICAL_BATCH_SIZE)
            .select_as()
            .await
    }))
    .await
}

async fn append_lexical_hits(
    user: &User,
    firm_id: i64,
    candidates: Vec<RawChunkRow>,
    tokens: &[String],
    limit: usize,
    hits: &mut Vec<SearchHit>,
) -> laravel::Result<()> {
    for row in candidates {
        if hits.len() >= limit {
            break;
        }
        let Some(title) = verify_hit_visibility(user, firm_id, &row).await? else {
            continue;
        };
        let Some(snippet) = row.text() else {
            continue;
        };
        if !matches_tokens(&title, &snippet, tokens) {
            continue;
        }
        hits.push(SearchHit {
            chunk_id: row.id,
            source_type: row.source_type,
            source_id: row.source_id,
            chunk_index: row.chunk_index,
            legal_case_id: row.legal_case_id,
            title,
            snippet,
            distance: 0.0,
        });
    }
    Ok(())
}

fn matches_tokens(title: &str, snippet: &str, tokens: &[String]) -> bool {
    let hay_title = title.to_lowercase();
    let hay_snippet = snippet.to_lowercase();
    tokens
        .iter()
        .all(|token| hay_title.contains(token) || hay_snippet.contains(token))
}

/// Re-checks each candidate in Rust (fail-closed) and keeps the first `limit` visible ones.
async fn visible_hits(
    user: &User,
    firm_id: i64,
    candidates: Vec<RawChunkRow>,
    limit: usize,
) -> laravel::Result<Vec<SearchHit>> {
    let mut hits = Vec::with_capacity(limit.min(candidates.len()));
    for row in candidates {
        if hits.len() >= limit {
            break;
        }
        let Some(title) = verify_hit_visibility(user, firm_id, &row).await? else {
            continue;
        };
        let Some(snippet) = row.text() else {
            continue;
        };
        hits.push(SearchHit {
            chunk_id: row.id,
            source_type: row.source_type,
            source_id: row.source_id,
            chunk_index: row.chunk_index,
            legal_case_id: row.legal_case_id,
            title,
            snippet,
            distance: row.distance,
        });
    }
    Ok(hits)
}

async fn is_active_member(user_id: i64, firm_id: i64) -> laravel::Result<bool> {
    Ok(FirmUser::query()
        .filter(FirmUser::user_id.eq(user_id) & FirmUser::firm_id.eq(firm_id) & FirmUser::active.eq(true))
        .first()
        .await?
        .is_some())
}

/// Requested source types (all when empty) intersected with what the user may view.
async fn allowed_source_types(user: &User, firm_id: i64, requested: Vec<String>) -> laravel::Result<Vec<String>> {
    let permitted = permitted_source_types(user, firm_id).await?;
    let requested = if requested.is_empty() {
        vec![
            SOURCE_VAULT_DOCUMENT.to_string(),
            SOURCE_LEGAL_CASE.to_string(),
            SOURCE_PUBLICATION.to_string(),
            SOURCE_FIRM_MEMORY.to_string(),
        ]
    } else {
        requested
    };
    Ok(requested
        .into_iter()
        .filter(|src| permitted.iter().any(|allowed| allowed == src))
        .collect())
}

struct CandidateParams {
    vec_literal: String,
    firm_id: i64,
    model: String,
    dims: i32,
    sources_csv: String,
    legal_case_id: Option<i64>,
    user_id: i64,
    fetch_limit: i64,
}

const CANDIDATES_SQL: &str = "SELECT rc.id, rc.source_type, rc.source_id, rc.chunk_index, rc.legal_case_id,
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
             LIMIT $8";

async fn fetch_candidates(params: CandidateParams) -> laravel::Result<Vec<RawChunkRow>> {
    let p = &params;
    Box::pin(db::transaction(async |tx| {
        tx.query(CANDIDATES_SQL)
            .bind(&p.vec_literal)
            .bind(p.firm_id)
            .bind(p.model.as_str())
            .bind(p.dims)
            .bind(&p.sources_csv)
            .bind(p.legal_case_id)
            .bind(p.user_id)
            .bind(p.fetch_limit)
            .select_as()
            .await
    }))
    .await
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
        SOURCE_VAULT_DOCUMENT => vault_hit_title(user, firm_id, row).await,
        SOURCE_LEGAL_CASE => Ok(linked_case
            .filter(|case| case.id == row.source_id)
            .map(|case| case.text().title)),
        SOURCE_PUBLICATION => publication_hit_title(user, firm_id, row).await,
        SOURCE_FIRM_MEMORY => memory_hit_title(user, firm_id, row).await,
        _ => Ok(None),
    }
}

async fn vault_hit_title(user: &User, firm_id: i64, row: &RawChunkRow) -> laravel::Result<Option<String>> {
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
    Ok(Some(vault::title_or_number(&doc)))
}

async fn publication_hit_title(user: &User, firm_id: i64, row: &RawChunkRow) -> laravel::Result<Option<String>> {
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

async fn memory_hit_title(user: &User, firm_id: i64, row: &RawChunkRow) -> laravel::Result<Option<String>> {
    if !FirmMemoryPolicy::view_any(user, &firm_id).await {
        return Ok(None);
    }
    let Some(memory) = FirmMemory::query()
        .filter(
            FirmMemory::firm_id.eq(firm_id) & FirmMemory::id.eq(row.source_id) & FirmMemory::status.eq(STATUS_APPROVED),
        )
        .first()
        .await?
    else {
        return Ok(None);
    };
    if !memory.is_visible_to(user.id) || memory.legal_case_id != row.legal_case_id {
        return Ok(None);
    }
    let title = memory.title_encrypted.read("firm_memories", memory.id).ok().flatten();
    Ok(Some(
        title.cloned().unwrap_or_else(|| format!("Memória #{}", memory.id)),
    ))
}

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

pub(super) async fn permitted_source_types(user: &User, firm_id: i64) -> laravel::Result<Vec<&'static str>> {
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

pub(super) async fn verify_hit_visibility(
    user: &User,
    firm_id: i64,
    row: &RawChunkRow,
) -> laravel::Result<Option<String>> {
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

use super::*;

pub async fn purge_source_in(
    tx: &mut Transaction<'_>,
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
pub async fn purge_case_in(tx: &mut Transaction<'_>, firm_id: i64, legal_case_id: i64) -> laravel::Result<u64> {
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

pub async fn purge_firm_in(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<u64> {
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
pub(super) struct EncryptedContentRow {
    pub(super) id: i64,
    pub(super) firm_id: i64,
    pub(super) content_encrypted: Encrypted<String>,
}

#[derive(FromRow)]
pub(super) struct EncryptedFirmMemoryRow {
    pub(super) id: i64,
    pub(super) firm_id: i64,
    pub(super) title_encrypted: Encrypted<String>,
    pub(super) content_encrypted: Encrypted<String>,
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

pub(super) async fn rotate_firm_memories() -> laravel::Result<u64> {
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

pub(super) async fn rotate_table(select_sql: &'static str, update_sql: &'static str) -> laravel::Result<u64> {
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

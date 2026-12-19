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
struct EncryptedContentRow {
    pub(super) id: i64,
    pub(super) firm_id: i64,
    pub(super) content_encrypted: Encrypted<String>,
}

#[derive(FromRow)]
struct EncryptedFirmMemoryRow {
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

async fn rotate_firm_memories() -> laravel::Result<u64> {
    rotate_batches(rotate_memories_batch).await
}

async fn rotate_table(select_sql: &'static str, update_sql: &'static str) -> laravel::Result<u64> {
    rotate_batches(move |last_id| rotate_content_batch(select_sql, update_sql, last_id)).await
}

/// Runs `batch(last_id)` until it reports no more rows; returns the total rotated.
async fn rotate_batches<F, Fut>(batch: F) -> laravel::Result<u64>
where
    F: Fn(i64) -> Fut,
    Fut: Future<Output = laravel::Result<(Option<i64>, u64)>>,
{
    let mut total = 0_u64;
    let mut last_id = 0_i64;
    loop {
        let (next_id, rotated) = batch(last_id).await?;
        total += rotated;
        match next_id {
            Some(next_id) => last_id = next_id,
            None => return Ok(total),
        }
    }
}

async fn rotate_memories_batch(last_id: i64) -> laravel::Result<(Option<i64>, u64)> {
    Box::pin(db::transaction(async |tx| {
        let rows: Vec<EncryptedFirmMemoryRow> = tx
            .query(
                "SELECT id, firm_id, title_encrypted, content_encrypted
                 FROM firm_memories WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
            )
            .bind(last_id)
            .select_as()
            .await?;
        let Some(max_id) = rows.last().map(|row| row.id) else {
            return Ok((None, 0_u64));
        };
        let mut rotated = 0_u64;
        for row in rows {
            rotated += u64::from(rotate_memory_row(tx, &row).await?);
        }
        Ok((Some(max_id), rotated))
    }))
    .await
}

/// Re-encrypts the fields of one memory that still use the previous key; true when updated.
async fn rotate_memory_row(tx: &mut Transaction<'_>, row: &EncryptedFirmMemoryRow) -> laravel::Result<bool> {
    let new_title = reencrypt_if_stale(&row.title_encrypted)?;
    let new_content = reencrypt_if_stale(&row.content_encrypted)?;
    if new_title.is_none() && new_content.is_none() {
        return Ok(false);
    }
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
    Ok(true)
}

fn reencrypt_if_stale(field: &Encrypted<String>) -> laravel::Result<Option<String>> {
    if !field.uses_previous_key() {
        return Ok(None);
    }
    Ok(Some(crypt::encrypt_string(field.as_str())?))
}

async fn rotate_content_batch(
    select_sql: &'static str,
    update_sql: &'static str,
    last_id: i64,
) -> laravel::Result<(Option<i64>, u64)> {
    Box::pin(db::transaction(async |tx| {
        let rows: Vec<EncryptedContentRow> = tx.query(select_sql).bind(last_id).select_as().await?;
        let Some(max_id) = rows.last().map(|row| row.id) else {
            return Ok((None, 0_u64));
        };
        let mut rotated = 0_u64;
        for row in rows {
            let Some(reencrypted) = reencrypt_if_stale(&row.content_encrypted)? else {
                continue;
            };
            tx.query(update_sql)
                .bind(reencrypted)
                .bind(row.firm_id)
                .bind(row.id)
                .update()
                .await?;
            rotated += 1;
        }
        Ok((Some(max_id), rotated))
    }))
    .await
}

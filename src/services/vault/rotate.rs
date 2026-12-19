use laravel::db::{self, FromRow};

use super::envelope::{unwrap_data_key_with_key_id, wrap_data_key};

#[derive(FromRow)]
struct StoredKey {
    id: i64,
    firm_id: i64,
    data_key_encrypted: String,
}

#[derive(FromRow)]
struct StoredTranscript {
    id: i64,
    firm_id: i64,
    transcript_encrypted: Option<laravel::crypt::Encrypted<String>>,
}

#[derive(FromRow)]
struct GedDocEncrypted {
    id: i64,
    firm_id: i64,
    digitized_by_name_encrypted: Option<laravel::crypt::Encrypted<String>>,
    digitization_process_encrypted: Option<laravel::crypt::Encrypted<String>>,
    legal_hold_reason_encrypted: Option<laravel::crypt::Encrypted<String>>,
}

#[derive(FromRow)]
struct VersionRow {
    id: i64,
    firm_id: i64,
    document_id: i64,
    data_key_encrypted: String,
    change_note_encrypted: Option<laravel::crypt::Encrypted<String>>,
}

#[derive(FromRow)]
struct SingleEnc {
    id: i64,
    firm_id: i64,
    val: Option<laravel::crypt::Encrypted<String>>,
}

#[derive(FromRow)]
struct DisposalReqEnc {
    id: i64,
    firm_id: i64,
    reason_encrypted: laravel::crypt::Encrypted<String>,
    decision_note_encrypted: Option<laravel::crypt::Encrypted<String>>,
}

/// Re-wraps Vault data keys and re-encrypts stored transcripts after APP_KEY rotation.
/// Titles and file contents use their data keys and remain unchanged.
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    Box::pin(db::transaction(async |tx| rotate_all(tx).await)).await
}

async fn rotate_all(tx: &mut db::Transaction<'_>) -> laravel::Result<u64> {
    let mut rotated = rotate_document_keys(tx).await?;
    rotated += rotate_transcripts(tx).await?;
    rotated += rotate_ged_columns(tx).await?;
    rotated += rotate_immutable_tables(tx).await?;
    Ok(rotated)
}

/// Re-wraps `value` under the current key and writes it back when it still uses the previous key.
/// Returns how many rows were rewritten (0 or 1).
async fn rewrap_column(
    tx: &mut db::Transaction<'_>,
    sql: &'static str,
    value: Option<&laravel::crypt::Encrypted<String>>,
    firm_id: i64,
    id: i64,
) -> laravel::Result<u64> {
    let Some(value) = value.filter(|v| v.uses_previous_key()) else {
        return Ok(0);
    };
    let rewrapped = laravel::crypt::encrypt_string(value.as_str())?;
    tx.query(sql).bind(rewrapped).bind(firm_id).bind(id).update().await?;
    Ok(1)
}

/// Re-wraps a data key when it was wrapped under the previous key.
/// `aad_id` is the id bound into the envelope; `row_id` is the row the UPDATE targets.
async fn rewrap_data_key(
    tx: &mut db::Transaction<'_>,
    sql: &'static str,
    firm_id: i64,
    aad_id: i64,
    row_id: i64,
    data_key_encrypted: &str,
) -> laravel::Result<u64> {
    let (data_key, used_previous_key) = unwrap_data_key_with_key_id(firm_id, aad_id, data_key_encrypted)?;
    if !used_previous_key {
        return Ok(0);
    }
    let wrapped = wrap_data_key(firm_id, aad_id, &data_key)?;
    tx.query(sql).bind(wrapped).bind(firm_id).bind(row_id).update().await?;
    Ok(1)
}

async fn rotate_document_keys(tx: &mut db::Transaction<'_>) -> laravel::Result<u64> {
    let rows = tx
        .query("SELECT id,firm_id,data_key_encrypted FROM vault_documents WHERE erased_at IS NULL ORDER BY firm_id,id FOR UPDATE")
        .select_as::<StoredKey>()
        .await?;
    let mut rotated = 0;
    for row in rows {
        rotated += rewrap_data_key(
            tx,
            "UPDATE vault_documents SET data_key_encrypted=$1 WHERE firm_id=$2 AND id=$3",
            row.firm_id,
            row.id,
            row.id,
            &row.data_key_encrypted,
        )
        .await?;
    }
    Ok(rotated)
}

async fn rotate_transcripts(tx: &mut db::Transaction<'_>) -> laravel::Result<u64> {
    let transcripts = tx
        .query(
            "SELECT id,firm_id,transcript_encrypted FROM vault_documents
             WHERE erased_at IS NULL AND transcript_encrypted IS NOT NULL
             ORDER BY firm_id,id FOR UPDATE",
        )
        .select_as::<StoredTranscript>()
        .await?;
    let mut rotated = 0;
    for row in transcripts {
        rotated += rewrap_column(
            tx,
            "UPDATE vault_documents SET transcript_encrypted=$1 WHERE firm_id=$2 AND id=$3",
            row.transcript_encrypted.as_ref(),
            row.firm_id,
            row.id,
        )
        .await?;
    }
    Ok(rotated)
}

// Rotate new GED encrypted columns on vault_documents.
async fn rotate_ged_columns(tx: &mut db::Transaction<'_>) -> laravel::Result<u64> {
    let ged_docs = tx
        .query(
            "SELECT id, firm_id, digitized_by_name_encrypted, digitization_process_encrypted, legal_hold_reason_encrypted
             FROM vault_documents
             WHERE erased_at IS NULL
               AND (digitized_by_name_encrypted IS NOT NULL
                    OR digitization_process_encrypted IS NOT NULL
                    OR legal_hold_reason_encrypted IS NOT NULL)
             ORDER BY firm_id, id FOR UPDATE",
        )
        .select_as::<GedDocEncrypted>()
        .await?;
    let mut rotated = 0;
    for row in ged_docs {
        let columns = [
            (
                "UPDATE vault_documents SET digitized_by_name_encrypted = $1 WHERE firm_id = $2 AND id = $3",
                row.digitized_by_name_encrypted.as_ref(),
            ),
            (
                "UPDATE vault_documents SET digitization_process_encrypted = $1 WHERE firm_id = $2 AND id = $3",
                row.digitization_process_encrypted.as_ref(),
            ),
            (
                "UPDATE vault_documents SET legal_hold_reason_encrypted = $1 WHERE firm_id = $2 AND id = $3",
                row.legal_hold_reason_encrypted.as_ref(),
            ),
        ];
        for (sql, value) in columns {
            rotated += rewrap_column(tx, sql, value, row.firm_id, row.id).await?;
        }
    }
    Ok(rotated)
}

// Rotate immutable GED tables under transaction-local GUC with save/restore.
async fn rotate_immutable_tables(tx: &mut db::Transaction<'_>) -> laravel::Result<u64> {
    let prev_rotation = tx
        .query("SELECT current_setting('actaz.vault_key_rotation', true)")
        .scalar::<Option<String>>()
        .await?
        .flatten()
        .unwrap_or_default();
    tx.query("SELECT set_config('actaz.vault_key_rotation', 'on', true)")
        .statement()
        .await?;

    let mut rotated = rotate_versions(tx).await?;
    rotated += rotate_single_column(
        tx,
        "SELECT id, firm_id, reason_encrypted AS val
         FROM vault_document_lifecycle_logs
         WHERE reason_encrypted IS NOT NULL
         ORDER BY id FOR UPDATE",
        "UPDATE vault_document_lifecycle_logs SET reason_encrypted = $1 WHERE firm_id = $2 AND id = $3",
    )
    .await?;
    rotated += rotate_disposal_requests(tx).await?;
    rotated += rotate_single_column(
        tx,
        "SELECT id, firm_id, reason_encrypted AS val
         FROM vault_disposal_terms
         ORDER BY id FOR UPDATE",
        "UPDATE vault_disposal_terms SET reason_encrypted = $1 WHERE firm_id = $2 AND id = $3",
    )
    .await?;

    tx.query("SELECT set_config('actaz.vault_key_rotation', $1, true)")
        .bind(prev_rotation)
        .statement()
        .await?;
    Ok(rotated)
}

async fn rotate_versions(tx: &mut db::Transaction<'_>) -> laravel::Result<u64> {
    let versions = tx
        .query(
            "SELECT id, firm_id, document_id, data_key_encrypted, change_note_encrypted
             FROM vault_document_versions
             WHERE erased_at IS NULL
             ORDER BY firm_id, id FOR UPDATE",
        )
        .select_as::<VersionRow>()
        .await?;
    let mut rotated = 0;
    for row in versions {
        rotated += rewrap_data_key(
            tx,
            "UPDATE vault_document_versions SET data_key_encrypted = $1 WHERE firm_id = $2 AND id = $3",
            row.firm_id,
            row.document_id,
            row.id,
            &row.data_key_encrypted,
        )
        .await?;
        rotated += rewrap_column(
            tx,
            "UPDATE vault_document_versions SET change_note_encrypted = $1 WHERE firm_id = $2 AND id = $3",
            row.change_note_encrypted.as_ref(),
            row.firm_id,
            row.id,
        )
        .await?;
    }
    Ok(rotated)
}

/// Rotates one encrypted column per row; the SELECT must alias the column as `val`.
async fn rotate_single_column(
    tx: &mut db::Transaction<'_>,
    select_sql: &'static str,
    update_sql: &'static str,
) -> laravel::Result<u64> {
    let rows = tx.query(select_sql).select_as::<SingleEnc>().await?;
    let mut rotated = 0;
    for row in rows {
        rotated += rewrap_column(tx, update_sql, row.val.as_ref(), row.firm_id, row.id).await?;
    }
    Ok(rotated)
}

async fn rotate_disposal_requests(tx: &mut db::Transaction<'_>) -> laravel::Result<u64> {
    let disposal_reqs = tx
        .query(
            "SELECT id, firm_id, reason_encrypted, decision_note_encrypted
             FROM vault_disposal_requests
             ORDER BY id FOR UPDATE",
        )
        .select_as::<DisposalReqEnc>()
        .await?;
    let mut rotated = 0;
    for row in disposal_reqs {
        rotated += rewrap_column(
            tx,
            "UPDATE vault_disposal_requests SET reason_encrypted = $1 WHERE firm_id = $2 AND id = $3",
            Some(&row.reason_encrypted),
            row.firm_id,
            row.id,
        )
        .await?;
        rotated += rewrap_column(
            tx,
            "UPDATE vault_disposal_requests SET decision_note_encrypted = $1 WHERE firm_id = $2 AND id = $3",
            row.decision_note_encrypted.as_ref(),
            row.firm_id,
            row.id,
        )
        .await?;
    }
    Ok(rotated)
}

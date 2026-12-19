use laravel::db::{self, Transaction};
use laravel::storage;
use sha2::{Digest, Sha256};

use super::read::{contents, record_access_in};
use super::versions::by_filing_proof;
use crate::config::filesystems::VAULT_DISK;
use crate::models::{FilingProof, VaultDocument};
use crate::services::crm_funnel::field_error;

/// Erases a Vault document and all its versions, returning storage paths to delete after commit.
pub async fn erase_document_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    document_id: i64,
) -> laravel::Result<Option<String>> {
    let paths = erase_document_and_versions_in(tx, firm_id, document_id).await?;
    Ok(paths.into_iter().next().map(|(_, p)| p))
}

/// Erases a Vault document and all its encrypted versions inside `tx`, returning `(disk, storage_path)` pairs.
pub async fn erase_document_and_versions_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    document_id: i64,
) -> laravel::Result<Vec<(String, String)>> {
    let prev_erasure = enable_erasure_guard(tx).await?;

    let doc_row = tx
        .query(
            "SELECT disk, storage_path FROM vault_documents
             WHERE firm_id = $1 AND id = $2 AND erased_at IS NULL FOR UPDATE",
        )
        .bind(firm_id)
        .bind(document_id)
        .select_one_as::<(String, String)>()
        .await?;

    let Some(doc_entry) = doc_row else {
        restore_erasure_guard(tx, prev_erasure).await?;
        return Ok(Vec::new());
    };

    scrub_document_links(tx, firm_id, document_id).await?;
    let version_paths = erase_versions(tx, firm_id, document_id).await?;
    erase_document_row(tx, firm_id, document_id).await?;

    restore_erasure_guard(tx, prev_erasure).await?;
    Ok(collect_erased_paths(doc_entry, version_paths))
}

/// Turns the erasure flag on for this transaction and returns the previous value to restore later.
async fn enable_erasure_guard(tx: &mut Transaction<'_>) -> laravel::Result<String> {
    let prev_erasure = tx
        .query("SELECT current_setting('actaz.erasure', true)")
        .scalar::<Option<String>>()
        .await?
        .flatten()
        .unwrap_or_default();
    tx.query("SELECT set_config('actaz.erasure', 'on', true)")
        .statement()
        .await?;
    Ok(prev_erasure)
}

async fn restore_erasure_guard(tx: &mut Transaction<'_>, prev_erasure: String) -> laravel::Result<()> {
    tx.query("SELECT set_config('actaz.erasure', $1, true)")
        .bind(prev_erasure)
        .statement()
        .await?;
    Ok(())
}

/// Obligations and electronic signatures keep their records but lose the link to the erased document.
async fn scrub_document_links(tx: &mut Transaction<'_>, firm_id: i64, document_id: i64) -> laravel::Result<()> {
    // Expiration and obligation alerts (#68, ADR 0067): an obligation of the erased document keeps its date and status,
    // loses the document link, and its title and notes are scrubbed.
    let scrubbed_title = laravel::crypt::encrypt_string("[removido]")?;
    tx.query(
        "UPDATE document_obligations SET title_encrypted = $3, notes_encrypted = NULL, vault_document_id = NULL,
             updated_at = now() AT TIME ZONE 'UTC'
         WHERE firm_id = $1 AND vault_document_id = $2",
    )
    .bind(firm_id)
    .bind(document_id)
    .bind(scrubbed_title)
    .update()
    .await?;

    // Electronic signatures (#67, ADR 0068): a request keeps its status and digest, and loses the document link.
    Box::pin(crate::services::signing::scrub_document_in(tx, firm_id, document_id)).await?;
    Ok(())
}

/// Erases every live version row and returns the storage paths of those versions.
async fn erase_versions(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    document_id: i64,
) -> laravel::Result<Vec<(String, String)>> {
    let version_paths = tx
        .query(
            "SELECT disk, storage_path
             FROM vault_document_versions
             WHERE firm_id = $1 AND document_id = $2 AND erased_at IS NULL
             FOR UPDATE",
        )
        .bind(firm_id)
        .bind(document_id)
        .select_as::<(String, String)>()
        .await?;

    tx.query(
        "UPDATE vault_document_versions
         SET data_key_encrypted = '',
             change_note_encrypted = NULL,
             storage_path = 'erased/versions/' || firm_id::text || '/' || id::text,
             erased_at = now()
         WHERE firm_id = $1 AND document_id = $2 AND erased_at IS NULL",
    )
    .bind(firm_id)
    .bind(document_id)
    .update()
    .await?;
    Ok(version_paths)
}

async fn erase_document_row(tx: &mut Transaction<'_>, firm_id: i64, document_id: i64) -> laravel::Result<()> {
    tx.query(
        "UPDATE vault_documents
         SET title_encrypted = '',
             data_key_encrypted = '',
             transcript_encrypted = NULL,
             digitized_by_name_encrypted = NULL,
             digitization_process_encrypted = NULL,
             legal_hold_reason_encrypted = NULL,
             lifecycle_state = 'descartado',
             deleted_at = COALESCE(deleted_at, now()),
             updated_at = now(),
             erased_at = now()
         WHERE firm_id = $1 AND id = $2 AND erased_at IS NULL",
    )
    .bind(firm_id)
    .bind(document_id)
    .update()
    .await?;

    // Drafts generated from templates keep resolved merge-field values only while their Vault document exists (ADR 0066).
    tx.query(
        "UPDATE document_generations
         SET values_encrypted = NULL, scrubbed_at = now()
         WHERE firm_id = $1 AND vault_document_id = $2 AND values_encrypted IS NOT NULL",
    )
    .bind(firm_id)
    .bind(document_id)
    .update()
    .await?;
    Ok(())
}

/// The document's own path comes first; version paths equal to it are not repeated.
fn collect_erased_paths(doc_path: (String, String), version_paths: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut all_paths = Vec::with_capacity(1 + version_paths.len());
    all_paths.push(doc_path);
    for vp in version_paths {
        if vp.1 != all_paths[0].1 {
            all_paths.push(vp);
        }
    }
    all_paths
}

pub async fn discard_object(path: &str) -> laravel::Result<()> {
    storage::disk(VAULT_DISK)?.delete(path).await
}

type CleanupRow = (bool, Option<String>, Option<String>, i64, String);

/// Completes the durable cleanup step after a filing proof's verified Vault copy has committed.
pub async fn complete_source_cleanup(proof: &mut FilingProof) -> laravel::Result<()> {
    if !proof.source_cleanup_pending {
        return Ok(());
    }
    let firm_id = proof.firm_id;
    let proof_id = proof.id;
    Box::pin(db::transaction(async |tx| {
        cleanup_source_in_tx(tx, firm_id, proof_id).await
    }))
    .await?;
    proof.source_cleanup_pending = false;
    proof.source_cleanup_disk = None;
    proof.source_cleanup_path = None;
    Ok(())
}

async fn cleanup_source_in_tx(tx: &mut Transaction<'_>, firm_id: i64, proof_id: i64) -> laravel::Result<()> {
    let Some((pending, source_disk, source_path, size, sha256)) = load_cleanup_row(tx, firm_id, proof_id).await? else {
        return Err(laravel::abort(404));
    };
    if !pending {
        return Ok(());
    }
    let document = verified_vault_copy(firm_id, proof_id, size, &sha256).await?;
    let source_disk = source_disk.ok_or_else(|| laravel::abort(500))?;
    let source_path = source_path.ok_or_else(|| laravel::abort(500))?;
    if source_disk != document.disk || source_path != document.storage_path {
        storage::disk(&source_disk)?.delete(&source_path).await?;
    }
    tx.query(
        "UPDATE filing_proofs SET source_cleanup_pending=FALSE,source_cleanup_disk=NULL,source_cleanup_path=NULL
         WHERE firm_id=$1 AND id=$2 AND source_cleanup_pending=TRUE",
    )
    .bind(firm_id)
    .bind(proof_id)
    .update()
    .await?;
    Ok(())
}

async fn load_cleanup_row(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    proof_id: i64,
) -> laravel::Result<Option<CleanupRow>> {
    let row = tx
        .query(
            "SELECT source_cleanup_pending,source_cleanup_disk,source_cleanup_path,size,sha256
             FROM filing_proofs WHERE firm_id=$1 AND id=$2 FOR UPDATE",
        )
        .bind(firm_id)
        .bind(proof_id)
        .select_as::<CleanupRow>()
        .await?
        .into_iter()
        .next();
    Ok(row)
}

/// Checks the Vault copy of a filing proof against the recorded size and digest before its source is removed.
async fn verified_vault_copy(firm_id: i64, proof_id: i64, size: i64, sha256: &str) -> laravel::Result<VaultDocument> {
    let document = by_filing_proof(firm_id, proof_id)
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    let bytes = contents(&document).await?;
    if bytes.len() as i64 != size || hex::encode(Sha256::digest(&bytes)) != sha256 {
        return Err(laravel::abort(500));
    }
    Ok(document)
}

pub async fn soft_delete(user_id: i64, document: &mut VaultDocument) -> laravel::Result<()> {
    if document.deleted_at.is_some() {
        return Err(laravel::abort(404));
    }
    if document.retention_obligation || document.source_filing_proof_id.is_some() || document.kind == "receipt" {
        return Err(field_error(
            "document",
            "Este documento está sujeito a prazo legal de guarda e não pode ser removido antes do término.",
        ));
    }
    let deleted_at = laravel::now().timestamp();
    let (firm_id, document_id) = (document.firm_id, document.id);
    db::transaction(async |tx| soft_delete_in_tx(tx, firm_id, document_id, user_id, deleted_at).await).await?;
    document.deleted_at = Some(deleted_at);
    document.updated_at = deleted_at;
    Ok(())
}

async fn soft_delete_in_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    document_id: i64,
    user_id: i64,
    deleted_at: laravel::time::Timestamp,
) -> laravel::Result<()> {
    let retained = tx
        .query("SELECT retention_obligation OR source_filing_proof_id IS NOT NULL OR kind='receipt' FROM vault_documents WHERE firm_id=$1 AND id=$2 AND deleted_at IS NULL FOR UPDATE")
        .bind(firm_id)
        .bind(document_id)
        .scalar::<bool>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if retained {
        return Err(field_error(
            "document",
            "Este documento está sujeito a prazo legal de guarda e não pode ser removido antes do término.",
        ));
    }
    crate::services::signing::ensure_no_open_request_in(tx, firm_id, document_id).await?;
    let affected = tx
        .query(
            "UPDATE vault_documents SET deleted_at=$1,updated_at=$1 WHERE firm_id=$2 AND id=$3 AND deleted_at IS NULL",
        )
        .bind(deleted_at)
        .bind(firm_id)
        .bind(document_id)
        .update()
        .await?;
    if affected != 1 {
        return Err(laravel::abort(404));
    }
    crate::services::rag::purge_source_in(tx, firm_id, "vault_document", document_id).await?;
    record_access_in(tx, firm_id, document_id, user_id, "delete").await
}

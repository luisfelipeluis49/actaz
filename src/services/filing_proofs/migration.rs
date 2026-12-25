//! Moves a filing proof from its old storage into the Vault.

use laravel::db;
use sha2::Digest;

use super::FilingProofFiles;
use crate::models::{FilingProof, VaultDocument};
use crate::services::vault::{self, NewDocument};

/// Performs one resumable move. The row lock serializes competing commands for the same proof.
pub async fn migrate_one(firm_id: i64, proof_id: i64) -> laravel::Result<bool> {
    let needs_cleanup = Box::pin(db::transaction(async |tx| migrate_locked(tx, firm_id, proof_id).await)).await?;

    if !needs_cleanup {
        return Ok(false);
    }
    let mut proof = FilingProof::query()
        .filter(FilingProof::firm_id.eq(firm_id) & FilingProof::id.eq(proof_id))
        .first_or_fail()
        .await?;
    vault::complete_source_cleanup(&mut proof).await?;
    Ok(true)
}

/// Whether the old file still opens and is the one that was stored. A record that cannot be read is an error, not a loss.
pub async fn can_be_moved(proof_id: i64) -> laravel::Result<bool> {
    let proof = FilingProof::find_or_fail(proof_id).await?;
    let contents = proof.contents().await;
    Ok(contents.is_ok_and(|bytes| verify_proof(&proof, &bytes).is_ok()))
}

/// Locks the proof row and moves it; returns whether the old object still needs cleanup.
async fn migrate_locked(tx: &mut db::Transaction<'_>, firm_id: i64, proof_id: i64) -> laravel::Result<bool> {
    let proof = tx
        .query("SELECT * FROM filing_proofs WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(proof_id)
        .select_as::<FilingProof>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(404))?;
    if proof.erased_at.is_some() {
        return Ok(false);
    }
    match vault::by_filing_proof(firm_id, proof_id).await? {
        Some(document) => resume_move(tx, &proof, &document).await,
        None => move_into_vault(tx, &proof).await,
    }
}

/// The Vault already holds the proof: check it, then mark the old object for cleanup if still pointed at.
async fn resume_move(
    tx: &mut db::Transaction<'_>,
    proof: &FilingProof,
    document: &VaultDocument,
) -> laravel::Result<bool> {
    let bytes = vault::contents(document).await?;
    verify_proof(proof, &bytes)?;
    if proof.source_cleanup_pending {
        return Ok(true);
    }
    if proof.disk == document.disk && proof.storage_path == document.storage_path {
        return Ok(false);
    }
    set_cleanup_pending(tx, proof, document).await?;
    Ok(true)
}

/// The proof's case, the case's contact and the uploader, when still a member of the firm.
async fn proof_links(
    tx: &mut db::Transaction<'_>,
    proof: &FilingProof,
) -> laravel::Result<(i64, Option<i64>, Option<i64>)> {
    let firm_id = proof.firm_id;
    let case_id = tx
        .query("SELECT legal_case_id FROM deadlines WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(proof.deadline_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let contact_id = tx
        .query("SELECT contact_id FROM legal_cases WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(case_id)
        .select_as::<Option<i64>>()
        .await?
        .into_iter()
        .next()
        .flatten();
    let Some(user_id) = proof.uploaded_by_id else {
        return Ok((case_id, contact_id, None));
    };
    let uploaded_by_id = tx
        .query("SELECT user_id FROM firm_user WHERE firm_id=$1 AND user_id=$2")
        .bind(firm_id)
        .bind(user_id)
        .scalar::<i64>()
        .await?;
    Ok((case_id, contact_id, uploaded_by_id))
}

/// Writes the proof into the Vault, verifies the copy, and marks the old object for cleanup.
async fn move_into_vault(tx: &mut db::Transaction<'_>, proof: &FilingProof) -> laravel::Result<bool> {
    let bytes = proof.contents().await?;
    verify_proof(proof, &bytes)?;
    let (case_id, contact_id, uploaded_by_id) = proof_links(tx, proof).await?;
    let document_id = vault::reserve_document_id().await?;
    let prepared = vault::prepare_document(proof.firm_id, document_id, "Comprovante de protocolo", bytes).await?;
    let input = NewDocument {
        title: "Comprovante de protocolo",
        kind: "receipt",
        legal_case_id: Some(case_id),
        contact_id,
        uploaded_by_id,
        retention_obligation: true,
        source_filing_proof_id: Some(proof.id),
        record_upload: false,
    };
    let inserted_id = vault::insert_prepared(tx, &prepared, &input, Some(proof.id)).await?;
    let document = tx
        .query("SELECT * FROM vault_documents WHERE firm_id=$1 AND id=$2")
        .bind(proof.firm_id)
        .bind(inserted_id)
        .select_as::<VaultDocument>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(500))?;
    let target_bytes = vault::contents(&document).await?;
    verify_proof(proof, &target_bytes)?;
    if inserted_id != prepared.id {
        vault::discard_object(&prepared.storage_path).await?;
    }
    set_cleanup_pending(tx, proof, &document).await?;
    Ok(true)
}

async fn set_cleanup_pending(
    tx: &mut db::Transaction<'_>,
    proof: &FilingProof,
    document: &VaultDocument,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE filing_proofs SET disk=$1,storage_path=$2,source_cleanup_pending=TRUE,
            source_cleanup_disk=$3,source_cleanup_path=$4 WHERE firm_id=$5 AND id=$6",
    )
    .bind(&document.disk)
    .bind(&document.storage_path)
    .bind(&proof.disk)
    .bind(&proof.storage_path)
    .bind(proof.firm_id)
    .bind(proof.id)
    .update()
    .await?;
    Ok(())
}

fn verify_proof(proof: &FilingProof, bytes: &[u8]) -> laravel::Result<()> {
    if bytes.len() as i64 != proof.size || hex::encode(sha2::Sha256::digest(bytes)) != proof.sha256 {
        return Err(laravel::abort(500));
    }
    Ok(())
}

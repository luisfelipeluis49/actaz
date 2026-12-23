//! Re-sealing of filing proofs when their case is sealed or unsealed (#28 with #29). A proof still in its old
//! storage is moved to the Vault first; the old object is deleted last, so a failure never loses the proof.

use laravel::crypt;
use laravel::db::{self, Transaction};

use super::FilingProofFiles;
use super::migration::migrate_one;
use crate::models::FilingProof;
use crate::models::filing_proof::extension_for;

enum ResealStep {
    Complete,
    MigrateToVault,
    DeleteOldObject { disk: String, path: String },
}

/// Repeats [`reseal_one`] until the proof follows the sealing (a legacy file is moved to the Vault first).
pub(super) async fn reseal_to_completion(firm_id: i64, proof_id: i64, sealed: bool) -> laravel::Result<()> {
    loop {
        match Box::pin(reseal_one(firm_id, proof_id, sealed)).await? {
            ResealStep::Complete => return Ok(()),
            ResealStep::MigrateToVault => {
                migrate_one(firm_id, proof_id).await?;
            }
            ResealStep::DeleteOldObject { disk, path } => {
                laravel::storage::disk(&disk)?.delete(&path).await?;
                return Ok(());
            }
        }
    }
}

async fn reseal_one(firm_id: i64, proof_id: i64, sealed: bool) -> laravel::Result<ResealStep> {
    Box::pin(db::transaction(async |tx| {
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
            return Ok(ResealStep::Complete);
        }
        let linked_document = tx
            .query("SELECT disk,storage_path FROM vault_documents WHERE firm_id=$1 AND source_filing_proof_id=$2")
            .bind(firm_id)
            .bind(proof_id)
            .select_as::<(String, String)>()
            .await?
            .into_iter()
            .next();
        match linked_document {
            Some(document) => reseal_vaulted(tx, &proof, document, sealed).await,
            None => reseal_legacy(tx, proof, sealed).await,
        }
    }))
    .await
}

/// The protocol number and return reason as stored for a case that is (or is no longer) sealed.
fn resealed_text(proof: &FilingProof, sealed: bool) -> laravel::Result<(String, Option<String>)> {
    let protocol_number = proof.protocol_number_text()?;
    let return_reason = proof.return_reason_text()?;
    if !sealed {
        return Ok((protocol_number, return_reason));
    }
    Ok((
        crypt::encrypt_string(&protocol_number)?,
        return_reason.map(|reason| crypt::encrypt_string(&reason)).transpose()?,
    ))
}

/// A proof already in the Vault: only its text columns follow the case's sealing.
async fn reseal_vaulted(
    tx: &mut Transaction<'_>,
    proof: &FilingProof,
    (document_disk, document_path): (String, String),
    sealed: bool,
) -> laravel::Result<ResealStep> {
    if proof.source_cleanup_pending || proof.disk != document_disk || proof.storage_path != document_path {
        return Ok(ResealStep::MigrateToVault);
    }
    if proof.is_encrypted == sealed {
        return Ok(ResealStep::Complete);
    }
    let (protocol_number, return_reason) = resealed_text(proof, sealed)?;
    tx.query(
        "UPDATE filing_proofs SET protocol_number=$1,return_reason=$2,is_encrypted=$3,updated_at=now()
         WHERE firm_id=$4 AND id=$5",
    )
    .bind(protocol_number)
    .bind(return_reason)
    .bind(sealed)
    .bind(proof.firm_id)
    .bind(proof.id)
    .update()
    .await?;
    Ok(ResealStep::Complete)
}

/// A proof still in its old storage: write the re-encoded file first, delete the old object last.
async fn reseal_legacy(tx: &mut Transaction<'_>, proof: FilingProof, sealed: bool) -> laravel::Result<ResealStep> {
    if proof.source_cleanup_pending {
        return Err(laravel::abort(500));
    }
    if proof.is_encrypted == sealed {
        return Ok(ResealStep::Complete);
    }
    let bytes = proof.contents().await?;
    let (protocol_number, return_reason) = resealed_text(&proof, sealed)?;
    let storage_path = write_resealed_object(&proof, bytes, sealed).await?;
    tx.query(
        "UPDATE filing_proofs SET disk=$1,storage_path=$2,protocol_number=$3,return_reason=$4,
            is_encrypted=$5,updated_at=now() WHERE firm_id=$6 AND id=$7",
    )
    .bind(&proof.disk)
    .bind(&storage_path)
    .bind(protocol_number)
    .bind(return_reason)
    .bind(sealed)
    .bind(proof.firm_id)
    .bind(proof.id)
    .update()
    .await?;
    Ok(ResealStep::DeleteOldObject {
        disk: proof.disk,
        path: proof.storage_path,
    })
}

/// Writes the proof next to the old object: hex-encrypted when sealed, plain bytes otherwise.
async fn write_resealed_object(proof: &FilingProof, bytes: Vec<u8>, sealed: bool) -> laravel::Result<String> {
    let directory = proof.storage_path.rsplit_once('/').map_or("", |(dir, _)| dir);
    let name = laravel::str::ulid().to_string().to_lowercase();
    let disk = laravel::storage::disk(&proof.disk)?;
    if sealed {
        let path = format!("{directory}/{name}.bin");
        disk.put(&path, crypt::encrypt_string(&hex::encode(&bytes))?).await?;
        return Ok(path);
    }
    let path = format!("{directory}/{name}.{}", extension_for(&proof.mime));
    disk.put(&path, bytes).await?;
    Ok(path)
}

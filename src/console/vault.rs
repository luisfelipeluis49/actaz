use laravel::console::{Console, command};
use laravel::model::update;
use laravel::storage;
use sha2::Digest;

use crate::config::filesystems::VAULT_DISK;
use crate::models::{Deadline, FilingProof};
use crate::services::vault::{self, NewDocument};

/// Idempotently move existing filing-proof objects into encrypted Vault storage.
#[command("vault:migrate-filing-proofs")]
pub async fn migrate_filing_proofs(console: &mut Console) -> laravel::Result<()> {
    let proofs = FilingProof::query()
        .order_by(FilingProof::firm_id)
        .order_by(FilingProof::id)
        .get()
        .await?;
    let mut moved = 0;
    let mut already_moved = 0;
    for mut proof in proofs {
        let document = if let Some(document) = vault::by_filing_proof(proof.firm_id, proof.id).await? {
            document
        } else {
            let bytes = proof.contents().await?;
            verify_proof(&proof, &bytes)?;
            let deadline = Deadline::find_or_fail(proof.deadline_id).await?;
            vault::store_bytes(
                proof.firm_id,
                NewDocument {
                    title: "Comprovante de protocolo",
                    kind: "receipt",
                    legal_case_id: Some(deadline.legal_case_id),
                    contact_id: None,
                    uploaded_by_id: proof.uploaded_by_id,
                    source_filing_proof_id: Some(proof.id),
                    record_upload: false,
                },
                bytes,
            )
            .await?
        };

        let migrated_bytes = vault::contents(&document).await?;
        verify_proof(&proof, &migrated_bytes)?;
        let source_path = proof.storage_path.clone();
        let source_disk = proof.disk.clone();
        if source_disk != VAULT_DISK || source_path != document.storage_path {
            storage::disk(&source_disk)?.delete(&source_path).await?;
            update!(proof {
                disk: VAULT_DISK,
                storage_path: document.storage_path.clone(),
            })
            .await?;
            moved += 1;
        } else {
            already_moved += 1;
        }
    }
    console.success(format!(
        "{moved} comprovantes movidos; {already_moved} já estavam no Cofre."
    ));
    Ok(())
}

fn verify_proof(proof: &FilingProof, bytes: &[u8]) -> laravel::Result<()> {
    if bytes.len() as i64 != proof.size || hex::encode(sha2::Sha256::digest(bytes)) != proof.sha256 {
        return Err(laravel::abort(500));
    }
    Ok(())
}

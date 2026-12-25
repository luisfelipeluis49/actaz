//! The files of filing proofs (#29, ADR 0015): written to the Vault, read back, and moved or re-encrypted with their
//! case. The records are `models::filing_proof`.

pub mod migration;
mod reseal;

use std::time::Duration;

use laravel::time::Timestamp;
use laravel::{crypt, db};
use sha2::Digest;

use crate::models::deadline_workflow::invalid;
use crate::models::filing_proof::{MAX_PROOF_KILOBYTES, NewFilingProof, PROOF_MIME_TYPES};
use crate::models::{Deadline, FilingProof, LegalCase, User};
use crate::services::vault::{self, NewDocument};

/// Encrypted proofs are hex-encoded then encrypted, about 2.7× the plaintext; read them with room to spare.
const MAX_STORED_BYTES: u64 = 4 * MAX_PROOF_KILOBYTES * 1024;

/// What a [`FilingProof`] can do with its file. A trait only because the record is a layer below the Vault.
pub trait FilingProofFiles: Sized {
    /// Stores the upload in the Vault, encrypted before it reaches storage.
    fn store(
        deadline: &Deadline,
        legal_case: &LegalCase,
        actor: &User,
        new: NewFilingProof,
    ) -> impl Future<Output = laravel::Result<FilingProof>> + Send;

    /// Stores the upload in the Vault, optionally bounding ONLY the object-storage upload so a
    /// timeout never cancels an open database query or transaction (#436).
    fn store_with_upload_timeout(
        deadline: &Deadline,
        legal_case: &LegalCase,
        actor: &User,
        new: NewFilingProof,
        upload_timeout: Option<Duration>,
    ) -> impl Future<Output = laravel::Result<FilingProof>> + Send;

    /// The plaintext file, decrypted when stored encrypted.
    fn contents(&self) -> impl Future<Output = laravel::Result<Vec<u8>>> + Send;
}

impl FilingProofFiles for FilingProof {
    async fn store(
        deadline: &Deadline,
        legal_case: &LegalCase,
        actor: &User,
        new: NewFilingProof,
    ) -> laravel::Result<FilingProof> {
        Self::store_with_upload_timeout(deadline, legal_case, actor, new, None).await
    }

    async fn store_with_upload_timeout(
        deadline: &Deadline,
        legal_case: &LegalCase,
        actor: &User,
        new: NewFilingProof,
        upload_timeout: Option<Duration>,
    ) -> laravel::Result<FilingProof> {
        let uploaded = UploadedProof::upload(deadline, legal_case, new, upload_timeout).await?;
        let inserted = uploaded.insert(deadline, legal_case, actor).await;
        if inserted.is_err() {
            uploaded.discard().await;
        }
        inserted
    }

    async fn contents(&self) -> laravel::Result<Vec<u8>> {
        if self.erased_at.is_some() {
            return Err(laravel::abort_with(410, "Documento eliminado pelo prazo de retenção."));
        }
        if let Some(document) = vault::by_filing_proof(self.firm_id, self.id).await? {
            let contents = vault::contents(&document).await?;
            if contents.len() as i64 != self.size || hex::encode(sha2::Sha256::digest(&contents)) != self.sha256 {
                return Err(laravel::abort(500));
            }
            return Ok(contents);
        }

        let stored = laravel::storage::disk(&self.disk)?
            .get_with_limit(&self.storage_path, MAX_STORED_BYTES)
            .await?;
        if !self.is_encrypted {
            return Ok(stored.to_vec());
        }
        let encoded = crypt::decrypt_string(std::str::from_utf8(&stored).map_err(|_| laravel::abort(500))?)?;
        hex::decode(encoded).map_err(|_| laravel::abort(500))
    }
}

/// A proof whose encrypted file is stored and that has no row yet, so nobody can see it. It lets the row be written in
/// the transaction that files the deadline, without an upload while the deadline is locked.
pub struct UploadedProof {
    prepared: vault::PreparedDocument,
    row: ProofRow,
}

impl UploadedProof {
    pub async fn upload(
        deadline: &Deadline,
        legal_case: &LegalCase,
        new: NewFilingProof,
        upload_timeout: Option<Duration>,
    ) -> laravel::Result<UploadedProof> {
        let NewFilingProof {
            bytes,
            protocol_number,
            filed_at,
        } = new;
        let row = build_proof_row(&bytes, protocol_number, filed_at, legal_case.is_sealed)?;
        let document_id = vault::reserve_document_id().await?;
        let upload = Box::pin(vault::prepare_document(
            deadline.firm_id,
            document_id,
            "Comprovante de protocolo",
            bytes,
        ));
        let prepared = match upload_timeout {
            Some(limit) => tokio::time::timeout(limit, upload)
                .await
                .map_err(|_| laravel::abort_with(504, "Tempo esgotado ao arquivar o comprovante de protocolo."))??,
            None => upload.await?,
        };
        Ok(UploadedProof { prepared, row })
    }

    /// Writes the rows. When this or the transaction around it fails, call [`UploadedProof::discard`].
    pub async fn insert(
        &self,
        deadline: &Deadline,
        legal_case: &LegalCase,
        actor: &User,
    ) -> laravel::Result<FilingProof> {
        let proof_id = Box::pin(insert_proof(deadline, legal_case, actor, &self.prepared, &self.row)).await?;
        FilingProof::find_or_fail(proof_id).await
    }

    /// Removes the stored file of a proof that got no row.
    pub async fn discard(&self) {
        let _ = vault::discard_object(&self.prepared.storage_path).await;
    }
}

/// Makes a case's proofs follow its sealing (#28 with #29): encrypted when it is sealed, plain again when it is
/// unsealed, like its publications. Called from `services::case_sealing`. The new file is written before the row
/// points to it, and the old one is deleted last, so a failure never loses the proof.
pub async fn reseal_for_case(firm_id: i64, case_id: i64, sealed: bool) -> laravel::Result<()> {
    let deadline_ids = Deadline::query()
        .filter(Deadline::firm_id.eq(firm_id) & Deadline::legal_case_id.eq(case_id))
        .select_column(Deadline::id);
    let proof_ids = FilingProof::query()
        .filter(
            FilingProof::firm_id.eq(firm_id)
                & FilingProof::deadline_id.is_in(deadline_ids)
                & FilingProof::erased_at.is_null(),
        )
        .select_column(FilingProof::id)
        .get()
        .await?;
    for proof_id in proof_ids {
        reseal::reseal_to_completion(firm_id, proof_id, sealed).await?;
    }
    Ok(())
}

/// The `filing_proofs` columns computed from the upload, before the row exists.
struct ProofRow {
    protocol_number: String,
    filed_at: Timestamp,
    size: i64,
    mime: String,
    sha256: String,
    sealed: bool,
}

/// The content type, accepted by magic bytes (PDF, JPEG, PNG), and the size limit.
fn validated_proof_mime(bytes: &[u8]) -> laravel::Result<String> {
    let mime = vault::sniff_mime(bytes)
        .filter(|mime| PROOF_MIME_TYPES.contains(mime))
        .ok_or_else(|| invalid("proof", "Envie um arquivo PDF, JPG ou PNG."))?
        .to_string();
    if bytes.is_empty() || bytes.len() > MAX_PROOF_KILOBYTES as usize * 1024 {
        return Err(invalid("proof", "O comprovante deve ter até 5 MB."));
    }
    Ok(mime)
}

fn build_proof_row(
    bytes: &[u8],
    protocol_number: String,
    filed_at: Timestamp,
    sealed: bool,
) -> laravel::Result<ProofRow> {
    let mime = validated_proof_mime(bytes)?;
    Ok(ProofRow {
        protocol_number: if sealed {
            crypt::encrypt_string(&protocol_number)?
        } else {
            protocol_number
        },
        filed_at,
        size: i64::try_from(bytes.len()).unwrap_or(i64::MAX),
        mime,
        sha256: hex::encode(sha2::Sha256::digest(bytes)),
        sealed,
    })
}

/// Inserts the proof row and its Vault document in one transaction; returns the proof id.
async fn insert_proof(
    deadline: &Deadline,
    legal_case: &LegalCase,
    actor: &User,
    prepared: &vault::PreparedDocument,
    row: &ProofRow,
) -> laravel::Result<i64> {
    db::transaction(async |tx| {
        let proof_id = tx
            .query(
                "INSERT INTO filing_proofs (firm_id,deadline_id,uploaded_by_id,protocol_number,filed_at,disk,
                    storage_path,size,mime,sha256,is_encrypted,source_cleanup_pending,created_at,updated_at)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,FALSE,now(),now()) RETURNING id",
            )
            .bind(deadline.firm_id)
            .bind(deadline.id)
            .bind(Some(actor.id))
            .bind(&row.protocol_number)
            .bind(row.filed_at)
            .bind(&prepared.disk)
            .bind(&prepared.storage_path)
            .bind(row.size)
            .bind(&row.mime)
            .bind(&row.sha256)
            .bind(row.sealed)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
        let input = receipt_document(legal_case, actor, proof_id);
        vault::insert_prepared(tx, prepared, &input, Some(proof_id)).await?;
        Ok(proof_id)
    })
    .await
}

fn receipt_document<'a>(legal_case: &LegalCase, actor: &User, proof_id: i64) -> NewDocument<'a> {
    NewDocument {
        title: "Comprovante de protocolo",
        kind: "receipt",
        legal_case_id: Some(legal_case.id),
        contact_id: legal_case.contact_id,
        uploaded_by_id: Some(actor.id),
        retention_obligation: true,
        source_filing_proof_id: Some(proof_id),
        record_upload: true,
    }
}

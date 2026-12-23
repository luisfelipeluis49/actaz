//! Filing proofs (comprovantes de protocolo) of the deadline workflow (#29, ADR 0015).
//!
//! New proof files use the Vault's application-level AES-GCM encryption. Old rows remain readable until the
//! resumable vault migration moves them. Sealed-case protocol numbers and return reasons remain app-key encrypted.

use laravel::auth::policy;
use laravel::crypt;
use laravel::db;
use laravel::model::{model, update};
use laravel::time::Timestamp;
use serde::Serialize;
use sha2::Digest;

use crate::models::deadline_workflow::invalid;
use crate::models::{Deadline, FirmUser, LegalCase, User};
use crate::services::vault::{self, NewDocument};

mod reseal;

/// Upload limit for a proof (5 MiB), well under the 16 MB multipart default so the validator answers first.
pub const MAX_PROOF_KILOBYTES: u64 = 5 * 1024;
/// MIME types accepted by content (magic bytes), not by extension.
pub const PROOF_MIME_TYPES: [&str; 3] = ["application/pdf", "image/jpeg", "image/png"];
/// Encrypted proofs are hex-encoded then encrypted, about 2.7× the plaintext; read them with room to spare.
const MAX_STORED_BYTES: u64 = 4 * MAX_PROOF_KILOBYTES * 1024;

pub const REVIEW_APPROVED: &str = "approved";
pub const REVIEW_RETURNED: &str = "returned";

#[model]
pub struct FilingProof {
    pub id: i64,
    pub firm_id: i64,
    pub deadline_id: i64,
    pub uploaded_by_id: Option<i64>,
    /// Read through [`FilingProof::protocol_number_text`]: ciphertext when `is_encrypted`.
    #[serde(skip)]
    pub protocol_number: String,
    pub filed_at: Timestamp,
    #[serde(skip)]
    pub disk: String,
    #[serde(skip)]
    pub storage_path: String,
    pub size: i64,
    pub mime: String,
    pub sha256: String,
    #[default]
    pub is_encrypted: bool,
    #[default]
    pub source_cleanup_pending: bool,
    #[default]
    #[serde(skip)]
    pub source_cleanup_disk: Option<String>,
    #[default]
    #[serde(skip)]
    pub source_cleanup_path: Option<String>,
    #[default]
    #[serde(skip)]
    pub erased_at: Option<Timestamp>,
    pub review_status: Option<String>,
    pub reviewed_by_id: Option<i64>,
    pub reviewed_at: Option<Timestamp>,
    /// Read through [`FilingProof::return_reason_text`]: ciphertext when `is_encrypted`.
    #[serde(skip)]
    pub return_reason: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// What the filer submits with the proof file.
pub struct NewFilingProof {
    pub bytes: Vec<u8>,
    pub protocol_number: String,
    pub filed_at: Timestamp,
}

pub struct FilingProofPolicy;

#[policy]
impl FilingProofPolicy {
    /// Downloading needs `law.cases.view`; handlers load the proof through its visible deadline first, so another
    /// firm's proof or one of a sealed case the user is not on is a 404 before this runs.
    pub async fn view(user: &User, proof: &FilingProof) -> bool {
        FirmUser::user_has_permission(user.id, proof.firm_id, "law.cases.view")
            .await
            .unwrap_or(false)
    }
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

impl FilingProof {
    /// Stores the upload in the Vault, encrypted before it reaches storage.
    pub async fn store(
        deadline: &Deadline,
        legal_case: &LegalCase,
        actor: &User,
        new: NewFilingProof,
    ) -> laravel::Result<FilingProof> {
        Self::store_with_upload_timeout(deadline, legal_case, actor, new, None).await
    }

    /// Stores the upload in the Vault, optionally bounding ONLY the object-storage upload so a
    /// timeout never cancels an open database query or transaction (#436).
    pub async fn store_with_upload_timeout(
        deadline: &Deadline,
        legal_case: &LegalCase,
        actor: &User,
        new: NewFilingProof,
        upload_timeout: Option<std::time::Duration>,
    ) -> laravel::Result<FilingProof> {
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
        let inserted = Box::pin(insert_proof(deadline, legal_case, actor, &prepared, &row)).await;
        if inserted.is_err() {
            let _ = vault::discard_object(&prepared.storage_path).await;
        }
        let proof_id = inserted?;
        FilingProof::find_or_fail(proof_id).await
    }

    /// The deadline's most recent proof: the one a double-check reviews.
    pub async fn latest_for(deadline: &Deadline) -> laravel::Result<Option<FilingProof>> {
        FilingProof::query()
            .filter(FilingProof::deadline_id.eq(deadline.id) & FilingProof::firm_id.eq(deadline.firm_id))
            .order_by(FilingProof::id.desc())
            .first()
            .await
    }

    pub async fn all_for(deadline: &Deadline) -> laravel::Result<Vec<FilingProof>> {
        FilingProof::query()
            .filter(FilingProof::deadline_id.eq(deadline.id) & FilingProof::firm_id.eq(deadline.firm_id))
            .order_by(FilingProof::id.desc())
            .get()
            .await
    }

    /// The proof with this id on this deadline, or 404 (also for another deadline's or firm's proof).
    pub async fn find_for_deadline(deadline: &Deadline, proof_id: i64) -> laravel::Result<FilingProof> {
        FilingProof::query()
            .filter(
                FilingProof::id.eq(proof_id)
                    & FilingProof::deadline_id.eq(deadline.id)
                    & FilingProof::firm_id.eq(deadline.firm_id),
            )
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))
    }

    pub fn protocol_number_text(&self) -> laravel::Result<String> {
        if self.erased_at.is_some() {
            return Ok("Documento eliminado".to_string());
        }
        self.reveal(&self.protocol_number)
    }

    pub fn return_reason_text(&self) -> laravel::Result<Option<String>> {
        if self.erased_at.is_some() {
            return Ok(None);
        }
        self.return_reason
            .as_deref()
            .map(|reason| self.reveal(reason))
            .transpose()
    }

    /// The plaintext file, decrypted when stored encrypted.
    pub async fn contents(&self) -> laravel::Result<Vec<u8>> {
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

    /// Makes a case's proofs follow its sealing (#28 with #29): encrypted when it is sealed, plain again when it is
    /// unsealed, like its publications. Called from `LegalCase::write_text`. The new file is written before the row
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

    /// Neutral download name: never the client's filename, which could reveal a sealed case.
    pub fn download_name(&self) -> String {
        let extension = extension_for(&self.mime);
        format!("comprovante-protocolo-{}-{}.{extension}", self.deadline_id, self.id)
    }

    /// Records the double-check outcome; a return reason is encrypted like the protocol number.
    pub async fn record_review(
        &mut self,
        status: &str,
        reviewer: &User,
        reason: Option<String>,
    ) -> laravel::Result<()> {
        let reason = match reason {
            Some(reason) if self.is_encrypted => Some(crypt::encrypt_string(&reason)?),
            other => other,
        };
        update!(self {
            review_status: Some(status.to_string()),
            reviewed_by_id: Some(reviewer.id),
            reviewed_at: Some(laravel::now().timestamp()),
            return_reason: reason,
        })
        .await
    }

    fn reveal(&self, value: &str) -> laravel::Result<String> {
        if self.is_encrypted {
            return crypt::decrypt_string(value);
        }
        Ok(value.to_string())
    }
}

fn extension_for(mime: &str) -> &'static str {
    match mime {
        "application/pdf" => "pdf",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        _ => "bin",
    }
}

/// A proof as shown on the deadline page (decrypted; only build it for a user who may see the case).
#[derive(Serialize)]
pub struct FilingProofView {
    pub id: i64,
    pub protocol_number: String,
    pub filed_at: Timestamp,
    pub uploaded_by_id: Option<i64>,
    pub size: i64,
    pub mime: String,
    pub sha256: String,
    pub review_status: Option<String>,
    pub reviewed_by_id: Option<i64>,
    pub reviewed_at: Option<Timestamp>,
    pub return_reason: Option<String>,
    pub created_at: Timestamp,
}

impl FilingProof {
    pub fn view(&self) -> laravel::Result<FilingProofView> {
        Ok(FilingProofView {
            id: self.id,
            protocol_number: self.protocol_number_text()?,
            filed_at: self.filed_at,
            uploaded_by_id: self.uploaded_by_id,
            size: self.size,
            mime: self.mime.clone(),
            sha256: self.sha256.clone(),
            review_status: self.review_status.clone(),
            reviewed_by_id: self.reviewed_by_id,
            reviewed_at: self.reviewed_at,
            return_reason: self.return_reason_text()?,
            created_at: self.created_at,
        })
    }
}

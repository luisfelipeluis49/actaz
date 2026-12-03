//! Filing proofs (comprovantes de protocolo) of the deadline workflow (#29, ADR 0015).
//!
//! The file lives on the private [`FILING_PROOFS_DISK`] under `firms/{firm}/deadlines/{deadline}/{random}`; the
//! client's filename is never used or stored. For a sealed case (Art. 189 CPC, #28) the file bytes, the protocol
//! number and any return reason are encrypted with the application key (`laravel::crypt`), and the path ends in a
//! neutral `.bin`. Size, MIME type and SHA-256 always describe the plaintext.

use laravel::auth::policy;
use laravel::crypt;
use laravel::http::UploadedFile;
use laravel::model::{create, model, update};
use laravel::storage;
use laravel::time::Timestamp;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::config::filesystems::FILING_PROOFS_DISK;
use crate::models::deadline_workflow::invalid;
use crate::models::{Deadline, FirmUser, LegalCase, User};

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
pub struct NewFilingProof<'a> {
    pub file: &'a UploadedFile,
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

impl FilingProof {
    /// Stores the upload on the private disk (encrypted for a sealed case) and records it.
    pub async fn store(
        deadline: &Deadline,
        legal_case: &LegalCase,
        actor: &User,
        new: NewFilingProof<'_>,
    ) -> laravel::Result<FilingProof> {
        let bytes = new.file.bytes().await?;
        let mime = new
            .file
            .content_type()
            .filter(|mime| PROOF_MIME_TYPES.contains(mime))
            .ok_or_else(|| invalid("proof", "Envie um arquivo PDF, JPG ou PNG."))?
            .to_string();
        let sha256 = hex::encode(Sha256::digest(&bytes));
        let size = i64::try_from(bytes.len()).unwrap_or(i64::MAX);
        let sealed = legal_case.is_sealed;

        let directory = format!("firms/{}/deadlines/{}", deadline.firm_id, deadline.id);
        let name = laravel::str::ulid().to_string().to_lowercase();
        let disk = storage::disk(FILING_PROOFS_DISK)?;
        let (storage_path, protocol_number) = if sealed {
            let path = format!("{directory}/{name}.bin");
            disk.put(&path, crypt::encrypt_string(&hex::encode(&bytes))?).await?;
            (path, crypt::encrypt_string(&new.protocol_number)?)
        } else {
            let extension = new.file.extension().unwrap_or("bin");
            let path = format!("{directory}/{name}.{extension}");
            disk.put(&path, bytes).await?;
            (path, new.protocol_number)
        };

        create!(FilingProof {
            firm_id: deadline.firm_id,
            deadline_id: deadline.id,
            uploaded_by_id: Some(actor.id),
            protocol_number: protocol_number,
            filed_at: new.filed_at,
            disk: FILING_PROOFS_DISK,
            storage_path: storage_path,
            size: size,
            mime: mime,
            sha256: sha256,
            is_encrypted: sealed,
        })
        .await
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
        self.reveal(&self.protocol_number)
    }

    pub fn return_reason_text(&self) -> laravel::Result<Option<String>> {
        self.return_reason
            .as_deref()
            .map(|reason| self.reveal(reason))
            .transpose()
    }

    /// The plaintext file, decrypted when stored encrypted.
    pub async fn contents(&self) -> laravel::Result<Vec<u8>> {
        let stored = storage::disk(&self.disk)?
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
        let proofs = FilingProof::query()
            .filter(
                FilingProof::firm_id.eq(firm_id)
                    & FilingProof::deadline_id.is_in(deadline_ids)
                    & FilingProof::is_encrypted.eq(!sealed),
            )
            .get()
            .await?;
        for mut proof in proofs {
            let bytes = proof.contents().await?;
            let protocol_number = proof.protocol_number_text()?;
            let return_reason = proof.return_reason_text()?;
            let old_path = proof.storage_path.clone();
            let directory = old_path.rsplit_once('/').map_or("", |(dir, _)| dir).to_string();
            let name = laravel::str::ulid().to_string().to_lowercase();
            let disk = storage::disk(&proof.disk)?;

            let (storage_path, protocol_number, return_reason) = if sealed {
                let path = format!("{directory}/{name}.bin");
                disk.put(&path, crypt::encrypt_string(&hex::encode(&bytes))?).await?;
                (
                    path,
                    crypt::encrypt_string(&protocol_number)?,
                    return_reason.map(|r| crypt::encrypt_string(&r)).transpose()?,
                )
            } else {
                let path = format!("{directory}/{name}.{}", extension_for(&proof.mime));
                disk.put(&path, bytes).await?;
                (path, protocol_number, return_reason)
            };
            update!(proof {
                storage_path: storage_path,
                protocol_number: protocol_number,
                return_reason: return_reason,
                is_encrypted: sealed,
            })
            .await?;
            disk.delete(&old_path).await?;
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

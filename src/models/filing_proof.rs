//! Filing proofs (comprovantes de protocolo) of the deadline workflow (#29, ADR 0015).
//!
//! New proof files use the Vault's application-level AES-GCM encryption. Old rows remain readable until the
//! resumable vault migration moves them. `services::filing_proofs` writes, reads and reseals the files. Sealed-case protocol numbers and return reasons remain app-key encrypted.

use laravel::auth::policy;
use laravel::crypt;
use laravel::model::{model, update};
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{Deadline, FirmUser, User};
use crate::support::lenient_encrypted::{UNREADABLE_TEXT, report_unreadable};

/// Upload limit for a proof (5 MiB), well under the 16 MB multipart default so the validator answers first.
pub const MAX_PROOF_KILOBYTES: u64 = 5 * 1024;
/// MIME types accepted by content (magic bytes), not by extension.
pub const PROOF_MIME_TYPES: [&str; 3] = ["application/pdf", "image/jpeg", "image/png"];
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

impl FilingProof {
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

    /// For the page, which has other proofs beside this one.
    fn shown(&self, text: laravel::Result<String>) -> String {
        text.unwrap_or_else(|_| {
            report_unreadable("filing_proofs", self.id);
            UNREADABLE_TEXT.to_owned()
        })
    }

    fn reveal(&self, value: &str) -> laravel::Result<String> {
        if self.is_encrypted {
            return crypt::decrypt_string(value);
        }
        Ok(value.to_string())
    }
}

/// The file extension of a proof of this accepted type.
pub fn extension_for(mime: &str) -> &'static str {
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
            protocol_number: self.shown(self.protocol_number_text()),
            filed_at: self.filed_at,
            uploaded_by_id: self.uploaded_by_id,
            size: self.size,
            mime: self.mime.clone(),
            sha256: self.sha256.clone(),
            review_status: self.review_status.clone(),
            reviewed_by_id: self.reviewed_by_id,
            reviewed_at: self.reviewed_at,
            return_reason: self
                .return_reason_text()
                .unwrap_or_else(|error| Some(self.shown(Err(error)))),
            created_at: self.created_at,
        })
    }
}

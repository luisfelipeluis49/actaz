//! In-memory Vault document loader with SHA-256 & secrecy verification, main-petition ordering,
//! and bounded size checks for MNI (#436, #457).
//!
//! Reads plaintext document bytes strictly in memory from the encrypted Vault, checks every
//! document against the lawyer-confirmed SHA-256 and current confidentiality level right before
//! sending, places the main petition first (`idDocumento="1"`) with every attachment linked via
//! `idDocumentoVinculado="1"`, signs documents once with the unlocked A1 certificate, and wraps
//! bytes in `SecretBytes` so they are volatile-wiped on drop and never reach disk, logs, or errors.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::models::{LEVEL_SIGILOSO, VaultDocument};
use crate::services::court_filing::checklist::{ConfirmedAttachmentInput, compute_confirmed_manifest_sha256};
use crate::services::court_filing::credentials::SecretBytes;
use crate::services::court_filing::mni_cert::{CERTIFICATE_READER_BUSY, MniCertificateProvider};
use crate::services::court_filing::mni_schema::{MniDocumentPayload, tpu_document_code};
use crate::services::court_filing::{CourtFilerError, FilingAttachmentSpec, FilingRequest};
use crate::services::vault;

const MIB: i64 = 1024 * 1024;
pub const MAX_MNI_SINGLE_FILE_BYTES: i64 = 5 * MIB;
pub const MAX_MNI_TOTAL_BYTES: i64 = 30 * MIB;
pub const MAX_MNI_ATTACHMENTS: usize = 50;
pub const LARGE_MNI_PACKAGE_THRESHOLD_BYTES: i64 = MIB;
pub const MAX_CONCURRENT_LARGE_MNI_SENDS: usize = 4;
const LARGE_MNI_WAIT_TIMEOUT_SECS: u64 = 5;

/// Process-wide concurrency cap bounding peak memory when multiple large (up to 30 MiB)
/// MNI packages are decrypted, signed, base64-encoded, and uploaded at once (#457).
#[derive(Clone, Debug)]
pub struct MniConcurrencyGate {
    semaphore: Arc<Semaphore>,
    wait_timeout: Duration,
}

impl MniConcurrencyGate {
    pub fn new(max_concurrent: usize, wait_timeout: Duration) -> Self {
        Self {
            semaphore: Arc::new(Semaphore::new(max_concurrent.max(1))),
            wait_timeout,
        }
    }

    pub async fn acquire_permit(&self) -> Result<OwnedSemaphorePermit, CourtFilerError> {
        match tokio::time::timeout(self.wait_timeout, self.semaphore.clone().acquire_owned()).await {
            Ok(Ok(permit)) => Ok(permit),
            _ => Err(CourtFilerError::failure("mni_server_busy", true)),
        }
    }

    pub async fn acquire_if_large(&self, total_bytes: i64) -> Result<Option<OwnedSemaphorePermit>, CourtFilerError> {
        if total_bytes < LARGE_MNI_PACKAGE_THRESHOLD_BYTES {
            return Ok(None);
        }
        self.acquire_permit().await.map(Some)
    }
}

pub fn shared_large_send_gate() -> &'static MniConcurrencyGate {
    static GATE: OnceLock<MniConcurrencyGate> = OnceLock::new();
    GATE.get_or_init(|| {
        MniConcurrencyGate::new(
            MAX_CONCURRENT_LARGE_MNI_SENDS,
            Duration::from_secs(LARGE_MNI_WAIT_TIMEOUT_SECS),
        )
    })
}

pub struct A1SigningContext<'a> {
    pub provider: &'a dyn MniCertificateProvider,
    pub pfx: &'a SecretBytes,
    pub pin: &'a SecretBytes,
    pub signed_at_mni: &'a str,
}

pub struct VerifiedMniPackage {
    pub manifestante_id: Option<String>,
    pub documents: Vec<MniDocumentPayload>,
}

/// Loads all confirmed package documents from Vault in memory, verifies their SHA-256 digests
/// and current secrecy levels, puts the main petition first with attachments linked to it,
/// and optionally signs them in a single A1 batch before any network request is attempted.
pub async fn load_verified_mni_documents(
    request: &FilingRequest,
    signing: Option<&A1SigningContext<'_>>,
) -> Result<VerifiedMniPackage, CourtFilerError> {
    check_manifest_and_limits(request)?;
    let ordered = order_petition_first(&request.attachments)?;
    let mut documents = Vec::with_capacity(ordered.len());
    let mut running_bytes: i64 = 0;

    for (index, att) in ordered.into_iter().enumerate() {
        let doc_id = (index + 1).to_string();
        let linked_to = (index > 0).then(|| "1".to_string());
        let doc = load_one_document(request, att, doc_id, linked_to, &mut running_bytes).await?;
        documents.push(doc);
    }
    let manifestante_id = attach_a1_signatures(&mut documents, signing).await?;
    Ok(VerifiedMniPackage {
        manifestante_id,
        documents,
    })
}

/// Places the first `role == "petition"` attachment at index 0 regardless of attach order;
/// all other attachments follow in their original order so they link to the main petition (#457).
fn order_petition_first(attachments: &[FilingAttachmentSpec]) -> Result<Vec<&FilingAttachmentSpec>, CourtFilerError> {
    let main_idx = attachments
        .iter()
        .position(|a| a.role == "petition")
        .ok_or_else(|| CourtFilerError::validation("missing_main_petition"))?;
    let mut ordered = Vec::with_capacity(attachments.len());
    ordered.push(&attachments[main_idx]);
    for (idx, att) in attachments.iter().enumerate() {
        if idx != main_idx {
            ordered.push(att);
        }
    }
    Ok(ordered)
}

async fn attach_a1_signatures(
    documents: &mut [MniDocumentPayload],
    signing: Option<&A1SigningContext<'_>>,
) -> Result<Option<String>, CourtFilerError> {
    let Some(ctx) = signing else {
        return Ok(None);
    };
    let slices: Vec<&[u8]> = documents.iter().map(|d| d.bytes.as_slice()).collect();
    let batch = ctx
        .provider
        .sign_documents(ctx.pfx, ctx.pin, &slices, ctx.signed_at_mni)
        .await
        .map_err(|code| CourtFilerError::failure(code, code == CERTIFICATE_READER_BUSY))?;
    if batch.signatures.len() != documents.len() {
        return Err(CourtFilerError::failure("a1_sign_failed", false));
    }
    for (doc, sig) in documents.iter_mut().zip(batch.signatures) {
        doc.signature = Some(sig);
    }
    Ok(batch.manifestante_id)
}

fn check_manifest_and_limits(request: &FilingRequest) -> Result<(), CourtFilerError> {
    if request.attachments.is_empty() || request.attachments.len() > MAX_MNI_ATTACHMENTS {
        return Err(CourtFilerError::validation("invalid_attachment_count"));
    }
    let confirmed_inputs: Vec<ConfirmedAttachmentInput> = request
        .attachments
        .iter()
        .map(|a| ConfirmedAttachmentInput {
            position: a.position,
            role: a.role.clone(),
            document_sha256: a.document_sha256.clone(),
            size_bytes: a.size_bytes,
            confidentiality_level: a.confidentiality_level.clone(),
        })
        .collect();
    let manifest = compute_confirmed_manifest_sha256(
        &request.cnj_digits,
        &request.court_code,
        &request.petition_kind,
        request.case_is_sealed,
        &request.case_confidentiality_level,
        request.case_instance.as_deref(),
        &confirmed_inputs,
    );
    if manifest != request.confirmation_sha256 {
        return Err(CourtFilerError::validation("manifest_hash_mismatch"));
    }
    Ok(())
}

async fn load_one_document(
    request: &FilingRequest,
    att: &FilingAttachmentSpec,
    id_documento: String,
    id_documento_vinculado: Option<String>,
    running_bytes: &mut i64,
) -> Result<MniDocumentPayload, CourtFilerError> {
    check_size_budget(att.size_bytes, running_bytes)?;
    let doc = fetch_vault_document(request.firm_id, att.vault_document_id).await?;
    if doc.confidentiality_level != att.confidentiality_level {
        return Err(CourtFilerError::validation("attachment_secrecy_changed"));
    }
    let raw = vault::contents(&doc)
        .await
        .map_err(|_| CourtFilerError::failure("attachment_hash_mismatch", false))?;
    let bytes = SecretBytes::new(raw);
    verify_confirmed_bytes(att, &bytes)?;

    let doc_sealed = doc.confidentiality_level == LEVEL_SIGILOSO;
    let nivel_sigilo = if request.case_is_sealed || doc_sealed || att.is_sealed {
        1
    } else {
        0
    };
    Ok(MniDocumentPayload {
        id_documento,
        id_documento_vinculado,
        tipo_documento: tpu_document_code(&att.role),
        mimetype: att.mime_type.clone(),
        nivel_sigilo,
        hash_sha256: att.document_sha256.clone(),
        descricao: att.label.clone(),
        bytes,
        signature: None,
    })
}

fn check_size_budget(size_bytes: i64, running_bytes: &mut i64) -> Result<(), CourtFilerError> {
    if size_bytes <= 0 || size_bytes > MAX_MNI_SINGLE_FILE_BYTES {
        return Err(CourtFilerError::validation("attachment_size_exceeded"));
    }
    *running_bytes = running_bytes.saturating_add(size_bytes);
    if *running_bytes > MAX_MNI_TOTAL_BYTES {
        return Err(CourtFilerError::validation("package_size_exceeded"));
    }
    Ok(())
}

async fn fetch_vault_document(firm_id: i64, doc_id: i64) -> Result<VaultDocument, CourtFilerError> {
    VaultDocument::query()
        .filter(
            VaultDocument::firm_id.eq(firm_id)
                & VaultDocument::id.eq(doc_id)
                & VaultDocument::deleted_at.is_null()
                & VaultDocument::erased_at.is_null(),
        )
        .first()
        .await
        .map_err(|_| CourtFilerError::failure("vault_read_failed", false))?
        .ok_or_else(|| CourtFilerError::validation("attachment_missing_from_vault"))
}

fn verify_confirmed_bytes(att: &FilingAttachmentSpec, bytes: &SecretBytes) -> Result<(), CourtFilerError> {
    if bytes.len() as i64 != att.size_bytes {
        return Err(CourtFilerError::failure("attachment_hash_mismatch", false));
    }
    let actual_sha = hex::encode(Sha256::digest(bytes.as_slice()));
    if actual_sha != att.document_sha256 {
        return Err(CourtFilerError::failure("attachment_hash_mismatch", false));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn large_send_concurrency_gate_caps_permits_and_recovers_on_drop() {
        let gate = MniConcurrencyGate::new(2, Duration::from_millis(20));
        assert!(gate.acquire_if_large(1024).await.unwrap().is_none());
        let p1 = gate
            .acquire_if_large(LARGE_MNI_PACKAGE_THRESHOLD_BYTES)
            .await
            .unwrap()
            .expect("first permit");
        let _p2 = gate
            .acquire_if_large(LARGE_MNI_PACKAGE_THRESHOLD_BYTES)
            .await
            .unwrap()
            .expect("second permit");
        let busy = gate
            .acquire_if_large(LARGE_MNI_PACKAGE_THRESHOLD_BYTES)
            .await
            .expect_err("third must return busy");
        assert_eq!(busy, CourtFilerError::failure("mni_server_busy", true));
        assert!(!busy.handoff_required);
        drop(p1);
        assert!(
            gate.acquire_if_large(LARGE_MNI_PACKAGE_THRESHOLD_BYTES)
                .await
                .unwrap()
                .is_some()
        );
    }
}

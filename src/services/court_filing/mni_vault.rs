//! In-memory Vault document loader with SHA-256 verification and bounded size checks for MNI (#436).
//!
//! Reads plaintext document bytes strictly in memory from the encrypted Vault, checks every
//! document against the lawyer-confirmed SHA-256 right before sending, enforces per-file and
//! total size limits, signs documents once with the unlocked A1 certificate, and wraps bytes
//! in `SecretBytes` so they are volatile-wiped on drop and never reach disk, logs, or errors.

use sha2::{Digest, Sha256};

use crate::models::VaultDocument;
use crate::services::court_filing::checklist::{PreflightAttachmentInput, compute_manifest_sha256};
use crate::services::court_filing::credentials::SecretBytes;
use crate::services::court_filing::mni_cert::MniCertificateProvider;
use crate::services::court_filing::mni_schema::{MniDocumentPayload, tpu_document_code};
use crate::services::court_filing::{CourtFilerError, FilingAttachmentSpec, FilingRequest};
use crate::services::vault;

const MIB: i64 = 1024 * 1024;
pub const MAX_MNI_SINGLE_FILE_BYTES: i64 = 5 * MIB;
pub const MAX_MNI_TOTAL_BYTES: i64 = 30 * MIB;
pub const MAX_MNI_ATTACHMENTS: usize = 50;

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

/// Loads all confirmed package documents from Vault in memory, verifies their SHA-256 digests,
/// and optionally signs them in a single A1 batch before any network request is attempted.
pub async fn load_verified_mni_documents(
    request: &FilingRequest,
    signing: Option<&A1SigningContext<'_>>,
) -> Result<VerifiedMniPackage, CourtFilerError> {
    check_manifest_and_limits(request)?;
    let mut documents = Vec::with_capacity(request.attachments.len());
    let mut running_bytes: i64 = 0;

    for att in &request.attachments {
        let doc = load_one_document(request, att, &mut running_bytes).await?;
        documents.push(doc);
    }
    let manifestante_id = attach_a1_signatures(&mut documents, signing).await?;
    Ok(VerifiedMniPackage {
        manifestante_id,
        documents,
    })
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
        .map_err(|code| CourtFilerError::failure(code, false))?;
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
    let preflight_inputs: Vec<PreflightAttachmentInput> = request
        .attachments
        .iter()
        .map(|a| PreflightAttachmentInput {
            position: a.position,
            role: a.role.clone(),
            mime_type: a.mime_type.clone(),
            size_bytes: a.size_bytes,
            document_sha256: a.document_sha256.clone(),
        })
        .collect();
    let manifest = compute_manifest_sha256(
        &request.cnj_digits,
        &request.court_code,
        &request.petition_kind,
        &preflight_inputs,
    );
    if manifest != request.confirmation_sha256 {
        return Err(CourtFilerError::validation("manifest_hash_mismatch"));
    }
    Ok(())
}

async fn load_one_document(
    request: &FilingRequest,
    att: &FilingAttachmentSpec,
    running_bytes: &mut i64,
) -> Result<MniDocumentPayload, CourtFilerError> {
    check_size_budget(att.size_bytes, running_bytes)?;
    let doc = fetch_vault_document(request.firm_id, att.vault_document_id).await?;
    let raw = vault::contents(&doc)
        .await
        .map_err(|_| CourtFilerError::failure("attachment_hash_mismatch", false))?;
    let bytes = SecretBytes::new(raw);
    verify_confirmed_bytes(att, &bytes)?;

    let nivel_sigilo = if request.case_is_sealed || att.is_sealed { 1 } else { 0 };
    Ok(MniDocumentPayload {
        id_documento: att.position.to_string(),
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

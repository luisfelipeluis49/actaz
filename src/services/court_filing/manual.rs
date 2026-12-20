//! Assisted manual court-filing channel (#212).
//!
//! Validates the lawyer-uploaded protocol receipt (magic bytes PDF/JPEG/PNG, <= 5 MiB,
//! non-empty protocol number) without using network calls or court credentials.

use crate::models::filing_proof::{MAX_PROOF_KILOBYTES, PROOF_MIME_TYPES};
use crate::services::court_filing::{BoxFuture, CourtFiler, CourtFilerError, FilingRequest, FilingSubmissionResult};
use crate::services::vault;

const MAX_RECEIPT_BYTES: usize = MAX_PROOF_KILOBYTES as usize * 1024;
const MAX_PROTOCOL_CHARS: usize = 120;

#[derive(Clone, Copy, Debug, Default)]
pub struct ManualCourtFiler;

impl CourtFiler for ManualCourtFiler {
    fn channel(&self) -> &'static str {
        "manual"
    }

    fn submit<'a>(
        &'a self,
        request: &'a FilingRequest,
    ) -> BoxFuture<'a, Result<FilingSubmissionResult, CourtFilerError>> {
        Box::pin(async move { validate_manual_receipt(request) })
    }
}

fn validate_manual_receipt(request: &FilingRequest) -> Result<FilingSubmissionResult, CourtFilerError> {
    let receipt = request
        .manual_receipt
        .as_ref()
        .ok_or_else(|| CourtFilerError::validation("missing_receipt"))?;

    let protocol_number = receipt.protocol_number.trim();
    if protocol_number.is_empty() || protocol_number.chars().count() > MAX_PROTOCOL_CHARS {
        return Err(CourtFilerError::validation("invalid_protocol_number"));
    }

    if receipt.receipt_bytes.is_empty() || receipt.receipt_bytes.len() > MAX_RECEIPT_BYTES {
        return Err(CourtFilerError::validation("invalid_receipt_size"));
    }

    let mime = vault::sniff_mime(&receipt.receipt_bytes)
        .filter(|m| PROOF_MIME_TYPES.contains(m))
        .ok_or_else(|| CourtFilerError::validation("invalid_receipt_mime"))?;

    Ok(FilingSubmissionResult {
        protocol_number: protocol_number.to_string(),
        filed_at: receipt.filed_at,
        receipt_bytes: receipt.receipt_bytes.clone(),
        receipt_mime: mime.to_string(),
        external_reference: None,
        evidence_screenshots: Vec::new(),
    })
}

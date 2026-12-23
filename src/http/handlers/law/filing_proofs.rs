//! Downloading a filing proof (#29, ADR 0015): authorised, never inline, never sniffed.

use laravel::auth::Authenticated;
use laravel::http::Download;
use laravel::prelude::*;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::deadline_workflow::find_visible;
use crate::models::sealed_case_view::SURFACE_FILING_PROOF;
use crate::models::{FilingProof, FilingProofPolicy, SealedCaseView, User};
use crate::services::filing_proofs::FilingProofFiles;

/// Another firm's deadline or proof, a proof of another deadline, or a sealed case the user may not see: 404.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params((deadline_id, proof_id)): Params<(i64, i64)>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (deadline, legal_case) = find_visible(&user, ctx.firm.id, deadline_id).await?;
    let proof = FilingProof::find_for_deadline(&deadline, proof_id).await?;
    user.authorize(FilingProofPolicy::view, &proof).await?;
    let contents = proof.contents().await?;
    SealedCaseView::record(user.id, &legal_case, SURFACE_FILING_PROOF).await?;
    if let Some(document) = crate::services::vault::by_filing_proof(proof.firm_id, proof.id).await? {
        crate::services::vault::record_download(user.id, &document).await?;
    }

    Ok(Download::new(proof.download_name(), contents)
        .content_type(proof.mime.clone())
        .with_headers([
            ("x-content-type-options", "nosniff"),
            ("cache-control", "private, no-store"),
        ])
        .into_response())
}

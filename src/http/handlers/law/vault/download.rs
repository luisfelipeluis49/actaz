use laravel::auth::Authenticated;
use laravel::http::Download;
use laravel::prelude::*;

use super::{download_name, find_document, visible_case_for_document};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::sealed_case_view::SURFACE_VAULT;
use crate::models::{
    ConfidentialAccessLog, LEVEL_CONFIDENCIAL, LegalCase, SealedCaseView, User, VaultDocument, VaultDocumentPolicy,
    VaultDocumentVersion,
};
use crate::services::vault;

pub(super) async fn download(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::view, &ctx.firm.id).await?;
    let document = find_document(ctx.firm.id, id).await?;
    let legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    let bytes = vault::contents(&document).await?;
    vault::record_download(user.id, &document).await?;
    record_download_access(&user, ctx.firm.id, &document, legal_case).await?;
    Ok(Download::new(download_name(document.id, &document.mime_type), bytes)
        .content_type(document.mime_type.clone())
        .with_headers([
            ("x-content-type-options", "nosniff"),
            ("cache-control", "private, no-store"),
        ])
        .into_response())
}

pub(super) async fn download_version(
    Authenticated(user): Authenticated<User>,
    Params((id, version_id)): Params<(i64, i64)>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::view, &ctx.firm.id).await?;
    let document = find_document(ctx.firm.id, id).await?;
    let legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    let version = VaultDocumentVersion::query()
        .filter(
            VaultDocumentVersion::firm_id.eq(ctx.firm.id)
                & VaultDocumentVersion::document_id.eq(document.id)
                & VaultDocumentVersion::id.eq(version_id)
                & VaultDocumentVersion::erased_at.is_null(),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let bytes = vault::read_version_bytes(&version).await?;
    vault::record_download(user.id, &document).await?;
    record_download_access(&user, ctx.firm.id, &document, legal_case).await?;
    let name = version_file_name(document.id, version.version_number, &version.mime_type);
    Ok(Download::new(name, bytes)
        .content_type(version.mime_type)
        .with_headers([
            ("x-content-type-options", "nosniff"),
            ("cache-control", "private, no-store"),
        ])
        .into_response())
}

/// Logs a confidential download and, for a sealed case, the disclosure.
async fn record_download_access(
    user: &User,
    firm_id: i64,
    document: &VaultDocument,
    legal_case: Option<LegalCase>,
) -> laravel::Result<()> {
    if document.confidentiality_level == LEVEL_CONFIDENCIAL
        || legal_case
            .as_ref()
            .is_some_and(|c| !c.is_sealed && c.confidentiality_level == LEVEL_CONFIDENCIAL)
    {
        ConfidentialAccessLog::record_vault_access(
            firm_id,
            document.id,
            document.legal_case_id,
            user.id,
            "download",
            None,
        )
        .await?;
    }
    if let Some(legal_case) = legal_case {
        SealedCaseView::record(user.id, &legal_case, SURFACE_VAULT).await?;
    }
    Ok(())
}

fn version_file_name(document_id: i64, version_number: i32, mime_type: &str) -> String {
    let extension = download_name(document_id, mime_type)
        .rsplit('.')
        .next()
        .unwrap_or("bin")
        .to_string();
    format!("documento-{document_id}-v{version_number}.{extension}")
}

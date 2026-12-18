use laravel::auth::Authenticated;
use laravel::prelude::*;

use super::{PATH, find_document, visible_case_for_document};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::sealed_case_view::SURFACE_VAULT;
use crate::models::{SealedCaseView, User, VaultDocumentPolicy};
use crate::services::ged;
use crate::services::vault::MAX_DOCUMENT_BYTES;

pub(super) async fn store_version(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: super::super::secure_upload::SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::upload, &ctx.firm.id).await?;
    let document = find_document(ctx.firm.id, id).await?;
    let legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    let input = super::super::secure_upload::parse(request, "file", MAX_DOCUMENT_BYTES).await?;
    let expected_revision = input
        .fields
        .get("expected_revision")
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(document.revision);
    let change_note = input.fields.get("change_note").map(String::as_str);

    let version = Box::pin(ged::upload_new_version(
        ctx.firm.id,
        document.id,
        user.id,
        expected_revision,
        input.bytes,
        change_note,
    ))
    .await?;
    if let Some(legal_case) = legal_case {
        SealedCaseView::record(user.id, &legal_case, SURFACE_VAULT).await?;
    }
    Ok(Redirect::to(PATH).with("status", format!("Versão v{} salva no Cofre.", version.version_number)))
}

#[laravel::input]
#[validate(authenticated)]
pub struct RestoreVersionInput {
    pub expected_revision: i64,
    #[validate(max_length(500))]
    pub change_note: Option<String>,
}

pub(super) async fn restore_version(
    Authenticated(user): Authenticated<User>,
    Params((id, version_id)): Params<(i64, i64)>,
    Valid(input): Valid<RestoreVersionInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::upload, &ctx.firm.id).await?;
    let document = find_document(ctx.firm.id, id).await?;
    let _legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    let version = Box::pin(ged::restore_version(
        ctx.firm.id,
        document.id,
        version_id,
        user.id,
        input.expected_revision,
        input.change_note.as_deref(),
    ))
    .await?;
    Ok(Redirect::to(PATH).with("status", format!("Versão restaurada como v{}.", version.version_number)))
}

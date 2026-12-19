use laravel::auth::Authenticated;
use laravel::http::Download;
use laravel::prelude::*;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::sealed_case_view::SURFACE_VAULT;
use crate::models::{
    ConfidentialAccessLog, LEVEL_CONFIDENCIAL, LegalCase, LegalCasePolicy, SealedCaseView, User, VaultDocument,
    VaultDocumentPolicy, WhatsappMessage, WhatsappPolicy,
};
use crate::services::vault;

pub async fn download_media(
    Authenticated(user): Authenticated<User>,
    Params((thread_id, message_id)): Params<(i64, i64)>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(WhatsappPolicy::manage, ctx.firm.id).await?;
    user.authorize(VaultDocumentPolicy::view, &ctx.firm.id).await?;
    let document = load_media_document(ctx.firm.id, thread_id, message_id).await?;
    let legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    let bytes = vault::contents(&document).await?;
    vault::record_download(user.id, &document).await?;
    record_media_download_access(&user, ctx.firm.id, &document, legal_case).await?;
    Ok(
        Download::new(media_download_name(document.id, &document.mime_type), bytes)
            .content_type(document.mime_type)
            .with_headers([
                ("x-content-type-options", "nosniff"),
                ("cache-control", "private, no-store"),
            ])
            .into_response(),
    )
}

async fn visible_case_for_document(
    user: &User,
    firm_id: i64,
    document: &VaultDocument,
) -> laravel::Result<Option<LegalCase>> {
    let Some(case_id) = document.legal_case_id else {
        return Ok(None);
    };
    let legal_case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
    if !LegalCasePolicy::view(user, &legal_case).await {
        return Err(laravel::abort(404));
    }
    Ok(Some(legal_case))
}

async fn record_media_download_access(
    user: &User,
    firm_id: i64,
    document: &VaultDocument,
    legal_case: Option<LegalCase>,
) -> laravel::Result<()> {
    let is_confidential = document.confidentiality_level == LEVEL_CONFIDENCIAL
        || legal_case
            .as_ref()
            .is_some_and(|c| !c.is_sealed && c.confidentiality_level == LEVEL_CONFIDENCIAL);
    if is_confidential {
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

async fn load_media_document(firm_id: i64, thread_id: i64, message_id: i64) -> laravel::Result<VaultDocument> {
    let message = WhatsappMessage::query()
        .filter(
            WhatsappMessage::firm_id.eq(firm_id)
                & WhatsappMessage::thread_id.eq(thread_id)
                & WhatsappMessage::id.eq(message_id),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let doc_id = message.vault_document_id.ok_or_else(|| laravel::abort(404))?;
    VaultDocument::query()
        .filter(
            VaultDocument::firm_id.eq(firm_id)
                & VaultDocument::id.eq(doc_id)
                & VaultDocument::deleted_at.is_null()
                & VaultDocument::erased_at.is_null(),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

fn media_download_name(id: i64, mime: &str) -> String {
    let ext = match mime {
        "application/pdf" => "pdf",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/heic" => "heic",
        "image/heif" => "heif",
        "audio/wav" => "wav",
        "audio/ogg" => "ogg",
        "audio/mp3" | "audio/mpeg" => "mp3",
        "audio/m4a" => "m4a",
        "audio/webm" | "video/webm" => "webm",
        "video/mp4" => "mp4",
        _ => "bin",
    };
    format!("whatsapp-midia-{id}.{ext}")
}

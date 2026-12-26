use laravel::db;
use laravel::prelude::*;

use crate::http::middleware::{limit_secure_upload, secure_upload_csrf};
use crate::models::{LEVEL_SIGILOSO, LegalCase, LegalCasePolicy, User, VaultDocument};
use crate::services::crm_funnel::field_error;
use crate::services::vault;
use crate::services::whatsapp::webhook::UNNAMED_MEDIA_TITLE;
use crate::support::file_name::file_stem;
use crate::support::lenient_encrypted::report_unreadable;

mod download;
mod index;
mod lifecycle;
mod manage;
mod search;
mod upload;
mod versions;

pub use index::VaultFilterQuery;
pub use lifecycle::{LegalHoldInput, LifecycleTransitionInput, ReopenDocumentInput};
pub use manage::UpdateVaultConfidentialityInput;
pub(crate) use search::{DocumentHit, find_by_title};
pub use versions::RestoreVersionInput;

use download::{download, download_version};
use index::index;
use lifecycle::{reabrir, toggle_legal_hold, transition_lifecycle, verify_integrity};
use manage::{destroy, update_confidentiality};
use upload::store;
use versions::{restore_version, store_version};

const PATH: &str = "/erp/juridico/documentos";

pub fn routes(route: &mut Router) {
    route.get(PATH, index);
    route
        .post(PATH, store)
        .middleware(limit_secure_upload(11))
        .middleware(secure_upload_csrf);
    route.get("/erp/juridico/documentos/arquivos/{id}", download);
    route.get("/erp/juridico/documentos/{id}/versoes/{version_id}", download_version);
    route
        .post("/erp/juridico/documentos/{id}/versoes", store_version)
        .middleware(limit_secure_upload(11))
        .middleware(secure_upload_csrf);
    route.post(
        "/erp/juridico/documentos/{id}/versoes/{version_id}/restaurar",
        restore_version,
    );
    route.post("/erp/juridico/documentos/{id}/ciclo", transition_lifecycle);
    route.post("/erp/juridico/documentos/{id}/reabrir", reabrir);
    route.post("/erp/juridico/documentos/{id}/verificar-integridade", verify_integrity);
    route.post("/erp/juridico/documentos/{id}/bloqueio-legal", toggle_legal_hold);
    route.patch(
        "/erp/juridico/documentos/{id}/confidencialidade",
        update_confidentiality,
    );
    route.delete("/erp/juridico/documentos/{id}", destroy);
}

async fn find_document(firm_id: i64, id: i64) -> laravel::Result<VaultDocument> {
    VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(id) & VaultDocument::deleted_at.is_null())
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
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

/// The document's title as the name of the file, with its accents. A secret document (a sealed case, or marked
/// "sigiloso") keeps a neutral name, so that its title does not stay in a downloads folder.
pub(in crate::http::handlers) fn download_name(
    document: &VaultDocument,
    legal_case: Option<&LegalCase>,
    mime: &str,
    version: Option<i32>,
) -> laravel::Result<String> {
    let extension = extension_of(mime);
    let secret = document.confidentiality_level == LEVEL_SIGILOSO || legal_case.is_some_and(|case| case.is_sealed);
    let title = if secret {
        None
    } else {
        title_for_file(document)?.and_then(|title| file_stem(&title, extension))
    };
    let stem = title.unwrap_or_else(|| format!("documento-{}", document.id));
    let version = version.map_or_else(String::new, |number| format!("-v{number}"));
    Ok(format!("{stem}{version}.{extension}"))
}

/// WhatsApp sends pictures and voice messages without a name. Their stored title is the ID of the message, so what they
/// are and when they came says more.
fn title_for_file(document: &VaultDocument) -> laravel::Result<Option<String>> {
    // A title that no key opens gives the neutral name: the file itself may still open (#519).
    let Ok(title) = vault::title(document) else {
        report_unreadable("vault_documents", document.id);
        return Ok(None);
    };
    if !title.starts_with(UNNAMED_MEDIA_TITLE) {
        return Ok(Some(title));
    }
    let kind = match document.mime_type.split('/').next() {
        Some("image") => "Imagem",
        Some("audio") => "Áudio",
        Some("video") => "Vídeo",
        _ => "Arquivo",
    };
    let received = document.created_at.in_tz("America/Sao_Paulo")?;
    Ok(Some(format!(
        "{kind} do WhatsApp {}",
        received.strftime("%d-%m-%Y %Hh%M")
    )))
}

pub(in crate::http::handlers) fn extension_of(mime: &str) -> &'static str {
    match mime {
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
        "text/plain" => "txt",
        _ => "bin",
    }
}

async fn resolve_firm_user_name(firm_id: i64, user_id: Option<i64>) -> laravel::Result<Option<String>> {
    let Some(uid) = user_id else {
        return Ok(None);
    };
    db::query!(
        "SELECT u.name FROM users u JOIN firm_user fu ON fu.user_id = u.id WHERE fu.firm_id = {firm_id} AND u.id = {uid}"
    )
    .scalar::<String>()
    .await
}

fn document_row_is_visible(case_id: Option<i64>, visible_case: Option<&LegalCase>) -> bool {
    case_id.is_none() || visible_case.is_some()
}

fn required_field(
    fields: &std::collections::HashMap<String, String>,
    key: &str,
    message: &str,
) -> laravel::Result<String> {
    fields
        .get(key)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| field_error(key, message))
}

fn optional_id(fields: &std::collections::HashMap<String, String>, key: &str) -> laravel::Result<Option<i64>> {
    let Some(value) = fields
        .get(key)
        .map(String::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Ok(None);
    };
    value
        .parse::<i64>()
        .map(Some)
        .map_err(|_| field_error(key, "Selecione uma opção válida."))
}

#[cfg(test)]
mod tests {
    use super::document_row_is_visible;

    #[test]
    fn a_linked_document_is_skipped_when_case_recheck_denies_visibility() {
        assert!(!document_row_is_visible(Some(42), None));
        assert!(document_row_is_visible(None, None));
    }
}

use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::Download;
use laravel::http::middleware::LimitUploads;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;
use std::collections::HashSet;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::http::middleware::secure_upload_csrf;
use crate::models::confidentiality::level_rank;
use crate::models::sealed_case_view::SURFACE_VAULT;
use crate::models::{
    ConfidentialAccessLog, Contact, ContactPolicy, FirmSecurityPolicy, LEVEL_CONFIDENCIAL, LegalCase, LegalCasePolicy,
    SealedCaseView, User, VaultAccessLog, VaultDocument, VaultDocumentPolicy, record_activity,
};
use crate::services::crm_funnel::field_error;
use crate::services::vault::{self, DOCUMENT_KINDS, MAX_DOCUMENT_BYTES, NewDocument};

const PATH: &str = "/erp/juridico/documentos";

pub fn routes(route: &mut Router) {
    route.get(PATH, index);
    route
        .post(PATH, store)
        .middleware(LimitUploads::megabytes(11))
        .middleware(secure_upload_csrf);
    route.get("/erp/juridico/documentos/arquivos/{id}", download);
    route.patch(
        "/erp/juridico/documentos/{id}/confidencialidade",
        update_confidentiality,
    );
    route.delete("/erp/juridico/documentos/{id}", destroy);
}

#[derive(Serialize)]
struct DocumentRow {
    id: i64,
    title: String,
    kind: Option<String>,
    confidentiality_level: String,
    case_id: Option<i64>,
    case_label: Option<String>,
    contact_id: Option<i64>,
    contact_name: Option<String>,
    uploaded_by: Option<String>,
    size_bytes: Option<i64>,
    mime_type: Option<String>,
    sha256: Option<String>,
    created_at: Option<laravel::time::Timestamp>,
    can_delete: bool,
}

#[derive(Serialize)]
struct CaseOption {
    id: i64,
    label: String,
}

#[derive(Serialize)]
struct ContactOption {
    id: i64,
    name: String,
}

async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::view, &ctx.firm.id).await?;
    let documents = VaultDocument::query()
        .filter(
            VaultDocument::firm_id.eq(ctx.firm.id)
                & VaultDocument::deleted_at.is_null()
                & (VaultDocument::legal_case_id.is_null()
                    | VaultDocument::legal_case_id.is_in(
                        LegalCase::query()
                            .filter(LegalCase::disclosure_visibility(user.id, ctx.firm.id))
                            .select_column(LegalCase::id),
                    )),
        )
        .order_by(VaultDocument::id.desc())
        .limit(100)
        .get()
        .await?;
    let mut rows = Vec::with_capacity(documents.len());
    let mut disclosed_documents = Vec::with_capacity(documents.len());
    let mut disclosed_sealed_cases = HashSet::new();
    for document in documents {
        let legal_case = match document.legal_case_id {
            Some(case_id) => {
                let case = LegalCase::query()
                    .filter(LegalCase::id.eq(case_id) & LegalCase::visible_to(user.id, ctx.firm.id))
                    .first()
                    .await?;
                match case {
                    Some(case) if LegalCasePolicy::view(&user, &case).await => Some(case),
                    _ => None,
                }
            }
            None => None,
        };
        if !document_row_is_visible(document.legal_case_id, legal_case.as_ref())
            || !document.is_visible_to(&user).await?
        {
            continue;
        }
        let case_label = if let Some(legal_case) = &legal_case {
            let text = legal_case.text();
            Some(text.case_number.unwrap_or(text.title))
        } else {
            None
        };
        let title = vault::title(&document)?;
        let (contact_id, contact_name) = match document.contact_id {
            Some(id) if ContactPolicy::view_any(&user, ctx.firm.id).await => {
                let contact = Contact::query()
                    .filter(Contact::firm_id.eq(ctx.firm.id) & Contact::id.eq(id))
                    .first()
                    .await?;
                match contact {
                    Some(contact) => (Some(id), Some(contact.name)),
                    None => (None, None),
                }
            }
            Some(_) => (None, Some("Contato restrito".to_string())),
            None => (None, None),
        };
        let firm_id = ctx.firm.id;
        let uploaded_by = match document.uploaded_by_id {
            Some(user_id) => db::query!(
                "SELECT u.name FROM users u JOIN firm_user fu ON fu.user_id=u.id WHERE fu.firm_id={firm_id} AND u.id={user_id}"
            )
            .scalar::<String>()
            .await?,
            None => None,
        };
        rows.push(DocumentRow {
            id: document.id,
            title,
            kind: Some(document.kind.clone()),
            confidentiality_level: document.confidentiality_level.clone(),
            case_id: document.legal_case_id,
            case_label,
            contact_id,
            contact_name,
            uploaded_by,
            size_bytes: Some(document.size_bytes),
            mime_type: Some(document.mime_type.clone()),
            sha256: Some(document.sha256.clone()),
            created_at: Some(document.created_at),
            can_delete: !document.retention_obligation
                && document.source_filing_proof_id.is_none()
                && document.kind != "receipt",
        });
        disclosed_documents.push(document.id);
        if let Some(legal_case) = &legal_case
            && legal_case.is_sealed
        {
            disclosed_sealed_cases.insert(legal_case.id);
        }
    }

    let mut cases = Vec::new();
    if LegalCasePolicy::view_any(&user, ctx.firm.id).await {
        let visible_cases = LegalCase::query()
            .filter(LegalCase::visible_to(user.id, ctx.firm.id))
            .order_by(LegalCase::id.desc())
            .limit(100)
            .get()
            .await?;
        for legal_case in visible_cases {
            if LegalCasePolicy::view(&user, &legal_case).await {
                let text = legal_case.text();
                cases.push(CaseOption {
                    id: legal_case.id,
                    label: text.case_number.unwrap_or(text.title),
                });
            }
        }
    }
    let contacts = if ContactPolicy::view_any(&user, ctx.firm.id).await {
        Contact::query()
            .filter(Contact::firm_id.eq(ctx.firm.id))
            .order_by(Contact::name)
            .limit(100)
            .get()
            .await?
            .into_iter()
            .map(|contact| ContactOption {
                id: contact.id,
                name: contact.name,
            })
            .collect()
    } else {
        Vec::new()
    };

    for document_id in disclosed_documents {
        VaultAccessLog::record(ctx.firm.id, document_id, user.id, "view").await?;
    }
    for case_id in disclosed_sealed_cases {
        SealedCaseView::record_disclosure(ctx.firm.id, case_id, user.id, SURFACE_VAULT).await?;
    }

    let can_manage = VaultDocumentPolicy::upload(&user, &ctx.firm.id).await;
    Ok(inertia::render(
        "Erp/Law/Vault",
        props! {
            firm => ctx.firm,
            documents => rows,
            cases => cases,
            contacts => contacts,
            kinds => DOCUMENT_KINDS,
            can_manage => can_manage,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn store(
    Authenticated(user): Authenticated<User>,
    request: super::secure_upload::SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::upload, &ctx.firm.id).await?;
    let input = super::secure_upload::parse(request, "file", MAX_DOCUMENT_BYTES).await?;
    let title = required_field(&input.fields, "title", "Informe um título para o documento.")?;
    if title.chars().count() > 255 {
        return Err(field_error("title", "Use até 255 caracteres."));
    }
    let kind = required_field(&input.fields, "kind", "Selecione um tipo de documento.")?;
    if !DOCUMENT_KINDS.contains(&kind.as_str()) {
        return Err(field_error("kind", "Selecione um tipo de documento válido."));
    }
    let legal_case_id = optional_id(&input.fields, "legal_case_id")?;
    let contact_id = optional_id(&input.fields, "contact_id")?;

    let legal_case = match legal_case_id {
        Some(id) => {
            let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, id).await?;
            if !LegalCasePolicy::view(&user, &legal_case).await {
                return Err(laravel::abort(404));
            }
            Some(legal_case)
        }
        None => None,
    };
    if let Some(contact_id) = contact_id {
        let contact = Contact::query()
            .filter(Contact::firm_id.eq(ctx.firm.id) & Contact::id.eq(contact_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        user.authorize(ContactPolicy::view, &contact).await?;
        if legal_case
            .as_ref()
            .is_some_and(|case| case.contact_id.is_some_and(|id| id != contact_id))
        {
            return Err(field_error(
                "contact_id",
                "O contato selecionado não pertence ao processo.",
            ));
        }
    }

    let default_level = FirmSecurityPolicy::default_vault_level(ctx.firm.id).await?;
    let mut stored_doc = vault::store_bytes(
        ctx.firm.id,
        NewDocument {
            title: &title,
            kind: &kind,
            legal_case_id: legal_case.as_ref().map(|case| case.id),
            contact_id,
            uploaded_by_id: Some(user.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        input.bytes,
    )
    .await?;
    if default_level != crate::models::LEVEL_NORMAL {
        let doc_id = stored_doc.id;
        db::query!(
            "UPDATE vault_documents SET confidentiality_level = {default_level}
             WHERE firm_id = {ctx.firm.id} AND id = {doc_id}"
        )
        .update()
        .await?;
        stored_doc.confidentiality_level = default_level;
    }
    if let Some(legal_case) = legal_case {
        SealedCaseView::record(user.id, &legal_case, SURFACE_VAULT).await?;
    }
    Ok(Redirect::to(PATH).with("status", "Documento salvo no Cofre."))
}

async fn download(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::view, &ctx.firm.id).await?;
    let document = find_document(ctx.firm.id, id).await?;
    let legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    let bytes = vault::contents(&document).await?;
    vault::record_download(user.id, &document).await?;
    if document.confidentiality_level == LEVEL_CONFIDENCIAL
        || legal_case
            .as_ref()
            .is_some_and(|c| !c.is_sealed && c.confidentiality_level == LEVEL_CONFIDENCIAL)
    {
        ConfidentialAccessLog::record_vault_access(
            ctx.firm.id,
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
    Ok(Download::new(download_name(document.id, &document.mime_type), bytes)
        .content_type(document.mime_type.clone())
        .with_headers([
            ("x-content-type-options", "nosniff"),
            ("cache-control", "private, no-store"),
        ])
        .into_response())
}

async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut document = find_document(ctx.firm.id, id).await?;
    let _legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    if document.retention_obligation || document.source_filing_proof_id.is_some() || document.kind == "receipt" {
        return Err(field_error(
            "document",
            "Este documento está sujeito a prazo legal de guarda e não pode ser removido antes do término.",
        ));
    }
    user.authorize(VaultDocumentPolicy::delete, &document).await?;
    vault::soft_delete(user.id, &mut document).await?;
    Ok(Redirect::to(PATH).with("status", "Documento removido do Cofre."))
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

fn download_name(id: i64, mime: &str) -> String {
    let extension = match mime {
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
    };
    format!("documento-{id}.{extension}")
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateVaultConfidentialityInput {
    #[validate(required, one_of("normal", "confidencial", "sigiloso"))]
    pub confidentiality_level: String,
    #[validate(max_length(500))]
    pub reason: Option<String>,
}

async fn update_confidentiality(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<UpdateVaultConfidentialityInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let document = find_document(ctx.firm.id, id).await?;
    let _legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    user.authorize(VaultDocumentPolicy::delete, &document).await?;

    let current = document.confidentiality_level.clone();
    let target = input.confidentiality_level.clone();
    if current == target {
        return Ok(Redirect::to(PATH));
    }
    let reason = input
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map(str::to_string);
    if level_rank(&target) < level_rank(&current) && reason.is_none() {
        return Err(field_error(
            "reason",
            "Informe o motivo para reduzir o nível de confidencialidade do documento.",
        ));
    }

    db::transaction(async |_| {
        db::query!(
            "UPDATE vault_documents SET confidentiality_level = {target}, updated_at = NOW()
             WHERE firm_id = {ctx.firm.id} AND id = {document.id}"
        )
        .update()
        .await?;
        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "vault_document.confidentiality_changed",
            Some("VaultDocument"),
            Some(document.id),
            serde_json::json!({
                "from": current,
                "to": target,
                "reason": reason,
            }),
        )
        .await?;
        Ok(())
    })
    .await?;

    Ok(Redirect::to(PATH).with("status", "Confidencialidade do documento atualizada."))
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

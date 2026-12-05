use laravel::auth::Authenticated;
use laravel::http::{Download, UploadedFile};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::sealed_case_view::SURFACE_VAULT;
use crate::models::{
    Contact, ContactPolicy, LegalCase, LegalCasePolicy, SealedCaseView, User, VaultDocument, VaultDocumentPolicy,
};
use crate::services::crm_funnel::field_error;
use crate::services::vault::{self, DOCUMENT_KINDS, NewDocument};

const PATH: &str = "/erp/juridico/documentos";

pub fn routes(route: &mut Router) {
    route.get(PATH, index);
    route.post(PATH, store);
    route.get("/erp/juridico/documentos/arquivos/{id}", download);
    route.delete("/erp/juridico/documentos/{id}", destroy);
}

#[derive(Serialize)]
struct DocumentRow {
    id: i64,
    title: String,
    kind: Option<String>,
    case_id: Option<i64>,
    case_label: Option<String>,
    contact_id: Option<i64>,
    contact_name: Option<String>,
    uploaded_by: Option<String>,
    size_bytes: Option<i64>,
    mime_type: Option<String>,
    sha256: Option<String>,
    created_at: Option<laravel::time::Timestamp>,
    masked: bool,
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

#[laravel::input]
#[validate(authenticated)]
struct UploadDocument {
    #[validate(required, max_length(255))]
    title: String,
    #[validate(required, max_length(32))]
    kind: String,
    legal_case_id: Option<i64>,
    contact_id: Option<i64>,
    #[validate(required, mimes("application/pdf", "image/jpeg", "image/png"), max_kilobytes(10240))]
    file: UploadedFile,
}

async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::view, &ctx.firm.id).await?;
    let documents = VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(ctx.firm.id) & VaultDocument::deleted_at.is_null())
        .order_by(VaultDocument::id.desc())
        .limit(100)
        .get()
        .await?;
    let mut rows = Vec::with_capacity(documents.len());
    for document in documents {
        let legal_case = match document.legal_case_id {
            Some(case_id) if LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await? => {
                let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
                LegalCasePolicy::view(&user, &case).await.then_some(case)
            }
            Some(_) => None,
            None => None,
        };
        let masked = document.legal_case_id.is_some() && legal_case.is_none();
        let case_label = if masked {
            Some("Processo restrito".to_string())
        } else if let Some(legal_case) = &legal_case {
            SealedCaseView::record(user.id, legal_case, SURFACE_VAULT).await?;
            let text = legal_case.text();
            Some(text.case_number.unwrap_or(text.title))
        } else {
            None
        };
        let title = if masked {
            "Processo restrito".to_string()
        } else {
            document.title_encrypted.as_str().to_string()
        };
        let (contact_id, contact_name) = if !masked {
            match document.contact_id {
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
            }
        } else {
            (None, None)
        };
        vault::record_view(user.id, &document).await?;
        let uploaded_by = if masked {
            None
        } else {
            match document.uploaded_by_id {
                Some(id) => User::find(id).await?.map(|user| user.name),
                None => None,
            }
        };
        rows.push(DocumentRow {
            id: document.id,
            title,
            kind: (!masked).then(|| document.kind.clone()),
            case_id: if masked { None } else { document.legal_case_id },
            case_label,
            contact_id,
            contact_name,
            uploaded_by,
            size_bytes: (!masked).then_some(document.size_bytes),
            mime_type: (!masked).then(|| document.mime_type.clone()),
            sha256: (!masked).then(|| document.sha256.clone()),
            created_at: (!masked).then_some(document.created_at),
            masked,
            can_delete: !masked && document.source_filing_proof_id.is_none(),
        });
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
    .without_ssr())
}

async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<UploadDocument>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::upload, &ctx.firm.id).await?;
    if !DOCUMENT_KINDS.contains(&input.kind.as_str()) {
        return Err(field_error("kind", "Selecione um tipo de documento válido."));
    }

    let legal_case = match input.legal_case_id {
        Some(id) => {
            let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, id).await?;
            user.authorize(LegalCasePolicy::view, &legal_case).await?;
            Some(legal_case)
        }
        None => None,
    };
    if let Some(contact_id) = input.contact_id {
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

    let document = vault::store_upload(
        ctx.firm.id,
        NewDocument {
            title: &input.title,
            kind: &input.kind,
            legal_case_id: legal_case.as_ref().map(|case| case.id),
            contact_id: input.contact_id,
            uploaded_by_id: Some(user.id),
            source_filing_proof_id: None,
            record_upload: true,
        },
        &input.file,
    )
    .await?;
    if let Some(legal_case) = legal_case {
        SealedCaseView::record(user.id, &legal_case, SURFACE_VAULT).await?;
    }
    let _ = document;
    Ok(Redirect::to(PATH).with("status", "Documento salvo no Cofre."))
}

async fn download(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::view, &ctx.firm.id).await?;
    let document = find_document(ctx.firm.id, id).await?;
    let _legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    let bytes = vault::contents(&document).await?;
    vault::record_download(user.id, &document).await?;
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
    let legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if document.source_filing_proof_id.is_some() {
        return Err(laravel::abort(404));
    }
    user.authorize(VaultDocumentPolicy::delete, &document).await?;
    vault::soft_delete(user.id, &mut document).await?;
    if let Some(legal_case) = legal_case {
        SealedCaseView::record(user.id, &legal_case, SURFACE_VAULT).await?;
    }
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
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
    SealedCaseView::record(user.id, &legal_case, SURFACE_VAULT).await?;
    Ok(Some(legal_case))
}

fn download_name(id: i64, mime: &str) -> String {
    let extension = match mime {
        "application/pdf" => "pdf",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        _ => "bin",
    };
    format!("documento-{id}.{extension}")
}

use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::Download;
use laravel::http::middleware::LimitUploads;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil;
use serde::Serialize;
use std::collections::HashSet;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::http::middleware::secure_upload_csrf;
use crate::models::confidentiality::level_rank;
use crate::models::sealed_case_view::SURFACE_VAULT;
use crate::models::{
    ConfidentialAccessLog, Contact, ContactPolicy, FirmSecurityPolicy, LEVEL_CONFIDENCIAL, LIFECYCLE_STATES, LegalCase,
    LegalCasePolicy, ORIGIN_DIGITALIZADO, ORIGIN_NATO_DIGITAL, STATE_ARQUIVADO, STATE_RASCUNHO, STATE_SOLICITADO,
    SealedCaseView, User, VaultAccessLog, VaultDocument, VaultDocumentLifecycleLog, VaultDocumentPolicy,
    VaultDocumentVersion, record_activity,
};
use crate::services::crm_funnel::field_error;
use crate::services::ged::{self, DigitizationInput, TransitionInput};
use crate::services::vault::{self, DOCUMENT_KINDS, MAX_DOCUMENT_BYTES, NewDocument};

const PATH: &str = "/erp/juridico/documentos";

pub fn routes(route: &mut Router) {
    route.get(PATH, index);
    route
        .post(PATH, store)
        .middleware(LimitUploads::megabytes(11))
        .middleware(secure_upload_csrf);
    route.get("/erp/juridico/documentos/arquivos/{id}", download);
    route.get("/erp/juridico/documentos/{id}/versoes/{version_id}", download_version);
    route
        .post("/erp/juridico/documentos/{id}/versoes", store_version)
        .middleware(LimitUploads::megabytes(11))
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

#[laravel::query]
pub struct VaultFilterQuery {
    pub lifecycle_state: Option<String>,
}

#[derive(Serialize)]
struct VersionRow {
    id: i64,
    version_number: i32,
    mime_type: String,
    size_bytes: i64,
    sha256: String,
    uploaded_by: Option<String>,
    change_note: Option<String>,
    restored_from_version_id: Option<i64>,
    created_at: laravel::time::Timestamp,
}

#[derive(Serialize)]
struct LifecycleLogRow {
    id: i64,
    from_state: Option<String>,
    to_state: String,
    actor: Option<String>,
    reason: Option<String>,
    outside_platform_signed: bool,
    created_at: laravel::time::Timestamp,
}

#[derive(Serialize)]
struct DocumentRow {
    id: i64,
    title: String,
    kind: Option<String>,
    confidentiality_level: String,
    lifecycle_state: String,
    requires_review: bool,
    current_version_number: i32,
    revision: i64,
    allowed_transitions: Vec<String>,
    document_origin: String,
    digitized_at: Option<civil::Date>,
    digitized_by_name: Option<String>,
    digitization_document_type: Option<String>,
    digitization_process: Option<String>,
    last_integrity_check_at: Option<laravel::time::Timestamp>,
    last_integrity_status: Option<String>,
    retention_ends_on: Option<civil::Date>,
    legal_hold: bool,
    legal_hold_reason: Option<String>,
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
    versions: Vec<VersionRow>,
    lifecycle_logs: Vec<LifecycleLogRow>,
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

async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<VaultFilterQuery>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::view, &ctx.firm.id).await?;
    let selected_lifecycle_state = filters
        .lifecycle_state
        .as_deref()
        .map(str::trim)
        .filter(|s| LIFECYCLE_STATES.contains(s))
        .map(str::to_string);
    let mut query = VaultDocument::query().filter(
        VaultDocument::firm_id.eq(ctx.firm.id)
            & VaultDocument::deleted_at.is_null()
            & (VaultDocument::legal_case_id.is_null()
                | VaultDocument::legal_case_id.is_in(
                    LegalCase::query()
                        .filter(LegalCase::disclosure_visibility(user.id, ctx.firm.id))
                        .select_column(LegalCase::id),
                )),
    );
    if let Some(state) = &selected_lifecycle_state {
        query = query.filter(VaultDocument::lifecycle_state.eq(state.clone()));
    }
    let documents = query.order_by(VaultDocument::id.desc()).limit(100).get().await?;
    let can_manage_lifecycle = VaultDocumentPolicy::manage_lifecycle(&user, &ctx.firm.id).await;
    let can_dispose = VaultDocumentPolicy::dispose(&user, &ctx.firm.id).await;
    let firm_requires_review = FirmSecurityPolicy::require_document_review_for_firm(ctx.firm.id).await?;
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
        let uploaded_by = resolve_firm_user_name(firm_id, document.uploaded_by_id).await?;
        let versions_raw = VaultDocumentVersion::query()
            .filter(
                VaultDocumentVersion::firm_id.eq(firm_id)
                    & VaultDocumentVersion::document_id.eq(document.id)
                    & VaultDocumentVersion::erased_at.is_null(),
            )
            .order_by(VaultDocumentVersion::version_number.desc())
            .get()
            .await?;
        let mut versions = Vec::with_capacity(versions_raw.len());
        for v in versions_raw {
            let v_uploader = resolve_firm_user_name(firm_id, v.uploaded_by_id).await?;
            versions.push(VersionRow {
                id: v.id,
                version_number: v.version_number,
                mime_type: v.mime_type,
                size_bytes: v.size_bytes,
                sha256: v.sha256,
                uploaded_by: v_uploader,
                change_note: v.change_note_encrypted.map(|n| n.as_str().to_string()),
                restored_from_version_id: v.restored_from_version_id,
                created_at: v.created_at,
            });
        }
        let logs_raw = VaultDocumentLifecycleLog::query()
            .filter(
                VaultDocumentLifecycleLog::firm_id.eq(firm_id) & VaultDocumentLifecycleLog::document_id.eq(document.id),
            )
            .order_by(VaultDocumentLifecycleLog::id.desc())
            .limit(50)
            .get()
            .await?;
        let mut lifecycle_logs = Vec::with_capacity(logs_raw.len());
        for log in logs_raw {
            let actor = match log.user_id {
                Some(uid) => resolve_firm_user_name(firm_id, Some(uid)).await?,
                None => log.user_pseudonym,
            };
            lifecycle_logs.push(LifecycleLogRow {
                id: log.id,
                from_state: log.from_state,
                to_state: log.to_state,
                actor,
                reason: log.reason_encrypted.map(|r| r.as_str().to_string()),
                outside_platform_signed: log.outside_platform_signed,
                created_at: log.created_at,
            });
        }
        let eff_review = document.requires_review || firm_requires_review;
        let allowed_transitions = if can_manage_lifecycle {
            ged::allowed_next_states(&document.lifecycle_state, eff_review)
                .iter()
                .map(|s| (*s).to_string())
                .collect()
        } else {
            Vec::new()
        };
        rows.push(DocumentRow {
            id: document.id,
            title,
            kind: Some(document.kind.clone()),
            confidentiality_level: document.confidentiality_level.clone(),
            lifecycle_state: document.lifecycle_state.clone(),
            requires_review: eff_review,
            current_version_number: document.current_version_number,
            revision: document.revision,
            allowed_transitions,
            document_origin: document.document_origin.clone(),
            digitized_at: document.digitized_at,
            digitized_by_name: document.digitized_by_name_encrypted.map(|v| v.as_str().to_string()),
            digitization_document_type: document.digitization_document_type.clone(),
            digitization_process: document.digitization_process_encrypted.map(|v| v.as_str().to_string()),
            last_integrity_check_at: document.last_integrity_check_at,
            last_integrity_status: document.last_integrity_status.clone(),
            retention_ends_on: document.retention_ends_on,
            legal_hold: document.legal_hold,
            legal_hold_reason: document.legal_hold_reason_encrypted.map(|v| v.as_str().to_string()),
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
            versions,
            lifecycle_logs,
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
            lifecycle_states => LIFECYCLE_STATES,
            selected_lifecycle_state => selected_lifecycle_state,
            can_manage => can_manage,
            can_manage_lifecycle => can_manage_lifecycle,
            can_dispose => can_dispose,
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
    let initial_state = input
        .fields
        .get("lifecycle_state")
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(STATE_ARQUIVADO);
    if !matches!(initial_state, STATE_SOLICITADO | STATE_RASCUNHO | STATE_ARQUIVADO) {
        return Err(field_error("lifecycle_state", "Estado inicial inválido."));
    }
    let requires_review = input
        .fields
        .get("requires_review")
        .is_some_and(|v| v == "true" || v == "1" || v == "on");
    if requires_review && initial_state == STATE_ARQUIVADO {
        return Err(field_error(
            "lifecycle_state",
            "Documentos que exigem revisão devem iniciar em 'solicitado' ou 'rascunho'.",
        ));
    }
    let origin = input
        .fields
        .get("document_origin")
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(ORIGIN_NATO_DIGITAL);
    if origin != ORIGIN_NATO_DIGITAL && origin != ORIGIN_DIGITALIZADO {
        return Err(field_error("document_origin", "Origem do documento inválida."));
    }
    let digitized_at = if origin == ORIGIN_DIGITALIZADO {
        let raw = required_field(
            &input.fields,
            "digitized_at",
            "Informe a data da digitalização (Decreto 10.278/2020).",
        )?;
        Some(
            raw.parse::<civil::Date>()
                .map_err(|_| field_error("digitized_at", "Informe uma data válida (AAAA-MM-DD)."))?,
        )
    } else {
        None
    };
    let digitized_by_name = if origin == ORIGIN_DIGITALIZADO {
        Some(required_field(
            &input.fields,
            "digitized_by_name",
            "Informe o responsável pela digitalização (Decreto 10.278/2020).",
        )?)
    } else {
        None
    };
    let digitization_document_type = if origin == ORIGIN_DIGITALIZADO {
        Some(required_field(
            &input.fields,
            "digitization_document_type",
            "Informe o tipo documental (Decreto 10.278/2020).",
        )?)
    } else {
        None
    };
    let digitization_process = if origin == ORIGIN_DIGITALIZADO {
        Some(required_field(
            &input.fields,
            "digitization_process",
            "Informe a descrição do processo de digitalização (Decreto 10.278/2020).",
        )?)
    } else {
        None
    };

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
    if initial_state != STATE_ARQUIVADO || requires_review {
        let draft_author = if initial_state == STATE_RASCUNHO {
            Some(user.id)
        } else {
            None
        };
        db::query!(
            "UPDATE vault_documents
             SET lifecycle_state = {initial_state},
                 requires_review = {requires_review},
                 draft_author_id = {draft_author}
             WHERE firm_id = {ctx.firm.id} AND id = {stored_doc.id}"
        )
        .update()
        .await?;
    }
    if origin == ORIGIN_DIGITALIZADO {
        ged::save_digitization_metadata(
            ctx.firm.id,
            stored_doc.id,
            DigitizationInput {
                document_origin: origin,
                digitized_at,
                digitized_by_name: digitized_by_name.as_deref(),
                digitization_document_type: digitization_document_type.as_deref(),
                digitization_process: digitization_process.as_deref(),
            },
        )
        .await?;
    }
    if initial_state == STATE_ARQUIVADO
        && let Some(case) = &legal_case
        && matches!(case.status.as_str(), "closed" | "archived")
        && let Some(closed_on) = case.closed_on
    {
        db::transaction(async |tx| {
            ged::recompute_case_documents_retention_in(tx, ctx.firm.id, case.id, &case.status, Some(closed_on)).await
        })
        .await?;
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

async fn store_version(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: super::secure_upload::SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::upload, &ctx.firm.id).await?;
    let document = find_document(ctx.firm.id, id).await?;
    let legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    let input = super::secure_upload::parse(request, "file", MAX_DOCUMENT_BYTES).await?;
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

async fn download_version(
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
    let name = format!(
        "documento-{}-v{}.{}",
        document.id,
        version.version_number,
        download_name(document.id, &version.mime_type)
            .rsplit('.')
            .next()
            .unwrap_or("bin")
    );
    Ok(Download::new(name, bytes)
        .content_type(version.mime_type)
        .with_headers([
            ("x-content-type-options", "nosniff"),
            ("cache-control", "private, no-store"),
        ])
        .into_response())
}

#[laravel::input]
#[validate(authenticated)]
pub struct RestoreVersionInput {
    pub expected_revision: i64,
    #[validate(max_length(500))]
    pub change_note: Option<String>,
}

async fn restore_version(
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

#[laravel::input]
#[validate(authenticated)]
pub struct LifecycleTransitionInput {
    #[validate(required, max_length(24))]
    pub to_state: String,
    pub expected_revision: i64,
    #[validate(max_length(500))]
    pub reason: Option<String>,
    pub outside_platform_signed: Option<bool>,
}

async fn transition_lifecycle(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<LifecycleTransitionInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::manage_lifecycle, &ctx.firm.id)
        .await?;
    let document = find_document(ctx.firm.id, id).await?;
    let _legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    let updated = Box::pin(ged::transition_document(
        ctx.firm.id,
        document.id,
        user.id,
        TransitionInput {
            to_state: &input.to_state,
            expected_revision: input.expected_revision,
            reason: input.reason.as_deref(),
            outside_platform_signed: input.outside_platform_signed.unwrap_or(false),
            via_signing_flow: false,
        },
    ))
    .await?;
    Ok(Redirect::to(PATH).with("status", format!("Estado atualizado para {}.", updated.lifecycle_state)))
}

#[laravel::input]
#[validate(authenticated)]
pub struct ReopenDocumentInput {
    pub expected_revision: i64,
    #[validate(required, max_length(500))]
    pub reason: String,
    #[validate(max_length(500))]
    pub signed_justification: Option<String>,
}

async fn reabrir(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<ReopenDocumentInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::manage_lifecycle, &ctx.firm.id)
        .await?;
    let document = find_document(ctx.firm.id, id).await?;
    let _legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    Box::pin(ged::reabrir_document(
        ctx.firm.id,
        document.id,
        user.id,
        input.expected_revision,
        &input.reason,
        input.signed_justification.as_deref(),
    ))
    .await?;
    Ok(Redirect::to(PATH).with("status", "Documento reaberto para rascunho."))
}

async fn verify_integrity(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::view, &ctx.firm.id).await?;
    let document = find_document(ctx.firm.id, id).await?;
    let _legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    let ok = ged::verify_integrity(ctx.firm.id, &document, user.id).await?;
    if !ok {
        return Err(field_error(
            "integrity",
            "Falha na verificação de integridade: o arquivo armazenado foi adulterado ou está corrompido.",
        ));
    }
    Ok(Redirect::to(PATH).with("status", "Integridade verificada: hash SHA-256 íntegro."))
}

#[laravel::input]
#[validate(authenticated)]
pub struct LegalHoldInput {
    pub hold: bool,
    pub expected_revision: i64,
    #[validate(max_length(500))]
    pub reason: Option<String>,
}

async fn toggle_legal_hold(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<LegalHoldInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::manage_lifecycle, &ctx.firm.id)
        .await?;
    let document = find_document(ctx.firm.id, id).await?;
    let _legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    ged::set_legal_hold(
        ctx.firm.id,
        document.id,
        user.id,
        input.expected_revision,
        input.hold,
        input.reason.as_deref(),
    )
    .await?;
    Ok(Redirect::to(PATH).with(
        "status",
        if input.hold {
            "Bloqueio legal (legal hold) ativado para o documento."
        } else {
            "Bloqueio legal (legal hold) removido do documento."
        },
    ))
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

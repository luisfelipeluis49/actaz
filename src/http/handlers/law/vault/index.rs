use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil;
use serde::Serialize;
use std::collections::HashSet;

use super::{document_row_is_visible, resolve_firm_user_name};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::sealed_case_view::SURFACE_VAULT;
use crate::models::{
    Contact, ContactPolicy, FirmSecurityPolicy, LIFECYCLE_STATES, LegalCase, LegalCasePolicy, SealedCaseView, User,
    VaultAccessLog, VaultDocument, VaultDocumentLifecycleLog, VaultDocumentPolicy, VaultDocumentVersion,
};
use crate::services::ged;
use crate::services::vault::{self, DOCUMENT_KINDS};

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

pub(super) async fn index(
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

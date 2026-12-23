//! Read handlers (`index` and `show`) for assisted court-filing packages (#212).

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::{Timestamp, civil};
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::filing_package::{
    SEALED_ATTACHMENT_PLACEHOLDER, attachment_role_label, petition_kind_label, status_label,
};
use crate::models::{
    Deadline, FilingAttempt, FilingPackage, FilingPackageAttachment, FilingPackagePolicy, LegalCase, User,
    VaultDocument,
};
use crate::services::court_filing::checklist::profile_for_code;
use crate::services::court_filing::{ChannelCapabilitySource, UnresolvedCaseHandoff, find_unresolved_case_handoff};
use crate::services::vault;

use super::{
    attachment_role_options, load_bot_filing, load_user_names, petition_kind_options, receipt_download_url,
    status_options, summary_row,
};

#[laravel::query]
#[derive(Serialize)]
pub struct PackageFilters {
    pub status: Option<String>,
    pub case_id: Option<i64>,
}

#[derive(Serialize)]
struct CaseCandidate {
    id: i64,
    title: String,
    case_number: Option<String>,
    is_sealed: bool,
}

#[derive(Serialize)]
struct PackageAuditFields {
    created_by_user_id: Option<i64>,
    created_by_name: Option<String>,
    confirmed_by_user_id: Option<i64>,
    confirmed_by_name: Option<String>,
    confirmed_at: Option<Timestamp>,
    confirmation_sha256: Option<String>,
    double_check_required: bool,
    double_checked_by_user_id: Option<i64>,
    double_checked_by_name: Option<String>,
    double_checked_at: Option<Timestamp>,
    filed_by_user_id: Option<i64>,
    filed_by_name: Option<String>,
    filed_at: Option<Timestamp>,
    protocol_number: Option<String>,
    secondary_protocol_number: Option<String>,
    protocol_unconfirmed: bool,
    filing_proof_id: Option<i64>,
    receipt_vault_document_id: Option<i64>,
    receipt_download_url: Option<String>,
    handoff_requires_court_check: bool,
    court_checked_by_user_id: Option<i64>,
    court_checked_by_name: Option<String>,
    court_checked_at: Option<Timestamp>,
    case_unresolved_handoff: Option<UnresolvedCaseHandoff>,
    revision: i64,
    created_at: Timestamp,
    updated_at: Timestamp,
}

#[derive(Serialize)]
struct PackageDetailView {
    id: i64,
    legal_case_id: i64,
    case_title: String,
    case_is_sealed: bool,
    case_instance: Option<String>,
    case_instance_label: &'static str,
    deadline_id: Option<i64>,
    title: String,
    cnj_number: String,
    court_code: String,
    court_system: String,
    court_label: &'static str,
    petition_kind: String,
    petition_kind_label: &'static str,
    classe_processual: Option<String>,
    assunto_processual: Option<String>,
    notes: Option<String>,
    status: String,
    status_label: &'static str,
    preflight_passed: bool,
    preflight_report: serde_json::Value,
    #[serde(flatten)]
    audit: PackageAuditFields,
}

#[derive(Serialize)]
struct LinkedDeadlineView {
    id: i64,
    title: String,
    fatal_deadline: civil::Date,
    soft_deadline: civil::Date,
    workflow_status: &'static str,
    workflow_label: &'static str,
}

#[derive(Serialize)]
struct AttachmentView {
    id: i64,
    vault_document_id: i64,
    role: String,
    role_label: &'static str,
    position: i32,
    label: String,
    document_sha256: String,
    size_bytes: i64,
    mime_type: String,
    created_at: Timestamp,
}

#[derive(Serialize)]
struct AvailableDocumentView {
    id: i64,
    title: String,
    kind: String,
    mime_type: String,
    size_bytes: i64,
}

#[derive(Serialize)]
struct AttemptView {
    id: i64,
    filer_channel: String,
    actor_user_id: Option<i64>,
    actor_name: Option<String>,
    status: String,
    error_code: Option<String>,
    receipt_sha256: Option<String>,
    created_at: Timestamp,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<PackageFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FilingPackagePolicy::view_any, &ctx.firm.id).await?;
    let rows = load_filtered_packages(&user, ctx.firm.id, &filters).await?;
    let (cases, case_map) = load_visible_cases(&user, ctx.firm.id).await?;
    let packages = rows
        .into_iter()
        .map(|p| summary_row(p, &case_map))
        .collect::<laravel::Result<Vec<_>>>()?;
    let can_manage = FilingPackagePolicy::create(&user, &ctx.firm.id).await;

    Ok(inertia::render(
        "Erp/Law/FilingPackages/Index",
        props! {
            firm => ctx.firm,
            packages => packages,
            filters => filters,
            cases => cases,
            petition_kinds => petition_kind_options(),
            statuses => status_options(),
            can_manage => can_manage,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn load_filtered_packages(
    user: &User,
    firm_id: i64,
    filters: &PackageFilters,
) -> laravel::Result<Vec<FilingPackage>> {
    let mut condition = FilingPackage::firm_id.eq(firm_id)
        & FilingPackage::legal_case_id.is_in(LegalCase::visible_ids(user.id, firm_id));
    if let Some(status) = filters.status.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        condition &= FilingPackage::status.eq(status.to_string());
    }
    if let Some(case_id) = filters.case_id {
        condition &= FilingPackage::legal_case_id.eq(case_id);
    }
    FilingPackage::query()
        .filter(condition)
        .order_by(FilingPackage::updated_at.desc())
        .order_by(FilingPackage::id.desc())
        .limit(100)
        .get()
        .await
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params(package_id): Params<i64>,
    caps: Inject<dyn ChannelCapabilitySource>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (package, legal_case) = FilingPackage::find_visible(&user, ctx.firm.id, package_id).await?;
    user.authorize(FilingPackagePolicy::view, &package).await?;

    let attachments = load_attachments(&user, ctx.firm.id, package.id).await?;
    let attempts = load_attempts(ctx.firm.id, package.id).await?;
    let linked_deadline = load_linked_deadline(ctx.firm.id, legal_case.id, package.deadline_id).await?;
    let available_documents = load_available_documents(&user, &legal_case).await?;
    let court_profile = profile_for_code(&package.court_code);
    let can_manage = FilingPackagePolicy::manage(&user, &package).await;
    let can_double_check =
        FilingPackagePolicy::double_check(&user, &package).await && package.confirmed_by_user_id != Some(user.id);
    let detail = build_detail_view(&package, &legal_case, &attempts).await?;
    let bot_filing = load_bot_filing(&ctx.firm, user.id, &package, &legal_case, &*caps).await?;

    Ok(inertia::render(
        "Erp/Law/FilingPackages/Show",
        props! {
            firm => ctx.firm,
            package => detail,
            court_profile => court_profile,
            linked_deadline => linked_deadline,
            attachments => attachments,
            available_documents => available_documents,
            attempts => attempts,
            attachment_roles => attachment_role_options(),
            can_manage => can_manage,
            can_double_check => can_double_check,
            bot_filing => bot_filing,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn load_visible_cases(
    user: &User,
    firm_id: i64,
) -> laravel::Result<(Vec<CaseCandidate>, HashMap<i64, (String, bool)>)> {
    let rows = LegalCase::query()
        .filter(LegalCase::visible_to(user.id, firm_id))
        .order_by(LegalCase::updated_at.desc())
        .limit(200)
        .get()
        .await?;
    let mut map = HashMap::with_capacity(rows.len());
    let mut candidates = Vec::with_capacity(rows.len());
    for case in rows {
        let text = case.text();
        map.insert(case.id, (text.title.clone(), case.is_sealed));
        candidates.push(CaseCandidate {
            id: case.id,
            title: text.title,
            case_number: text.case_number,
            is_sealed: case.is_sealed,
        });
    }
    Ok((candidates, map))
}

async fn build_detail_view(
    pkg: &FilingPackage,
    legal_case: &LegalCase,
    attempts: &[AttemptView],
) -> laravel::Result<PackageDetailView> {
    let case_unresolved_handoff = find_unresolved_case_handoff(pkg.firm_id, legal_case.id, pkg.id).await?;
    let ids = [
        pkg.created_by_user_id,
        pkg.confirmed_by_user_id,
        pkg.double_checked_by_user_id,
        pkg.filed_by_user_id,
        pkg.court_checked_by_user_id,
    ]
    .into_iter()
    .flatten()
    .chain(attempts.iter().filter_map(|a| a.actor_user_id));
    let names = load_user_names(ids).await?;
    assemble_detail_view(pkg, legal_case, &names, case_unresolved_handoff)
}

fn assemble_detail_view(
    pkg: &FilingPackage,
    legal_case: &LegalCase,
    names: &HashMap<i64, String>,
    case_unresolved_handoff: Option<UnresolvedCaseHandoff>,
) -> laravel::Result<PackageDetailView> {
    let meta = pkg.resolved_metadata()?;
    let profile = profile_for_code(&pkg.court_code);
    Ok(PackageDetailView {
        id: pkg.id,
        legal_case_id: pkg.legal_case_id,
        case_title: legal_case.text().title,
        case_is_sealed: legal_case.is_sealed,
        case_instance: legal_case.instance.clone(),
        case_instance_label: case_instance_label(legal_case.instance.as_deref()),
        deadline_id: pkg.deadline_id,
        title: meta.title,
        cnj_number: meta.cnj_number,
        court_code: pkg.court_code.clone(),
        court_system: pkg.court_system.clone(),
        court_label: profile.court_label,
        petition_kind: pkg.petition_kind.clone(),
        petition_kind_label: petition_kind_label(&pkg.petition_kind),
        classe_processual: meta.classe_processual,
        assunto_processual: meta.assunto_processual,
        notes: meta.notes,
        status: pkg.status.clone(),
        status_label: status_label(&pkg.status),
        preflight_passed: pkg.preflight_passed,
        preflight_report: pkg.preflight_report.clone(),
        audit: build_audit_fields(pkg, names, case_unresolved_handoff),
    })
}

fn build_audit_fields(
    pkg: &FilingPackage,
    names: &HashMap<i64, String>,
    case_unresolved_handoff: Option<UnresolvedCaseHandoff>,
) -> PackageAuditFields {
    let lookup = |id: Option<i64>| id.and_then(|u| names.get(&u).cloned());
    PackageAuditFields {
        created_by_user_id: pkg.created_by_user_id,
        created_by_name: lookup(pkg.created_by_user_id),
        confirmed_by_user_id: pkg.confirmed_by_user_id,
        confirmed_by_name: lookup(pkg.confirmed_by_user_id),
        confirmed_at: pkg.confirmed_at,
        confirmation_sha256: pkg.confirmation_sha256.clone(),
        double_check_required: pkg.double_check_required,
        double_checked_by_user_id: pkg.double_checked_by_user_id,
        double_checked_by_name: lookup(pkg.double_checked_by_user_id),
        double_checked_at: pkg.double_checked_at,
        filed_by_user_id: pkg.filed_by_user_id,
        filed_by_name: lookup(pkg.filed_by_user_id),
        filed_at: pkg.filed_at,
        protocol_number: pkg.protocol_number_text(),
        secondary_protocol_number: pkg.secondary_protocol_text(),
        protocol_unconfirmed: pkg.protocol_unconfirmed,
        filing_proof_id: pkg.filing_proof_id,
        receipt_vault_document_id: pkg.receipt_vault_document_id,
        receipt_download_url: receipt_download_url(pkg),
        handoff_requires_court_check: pkg.handoff_requires_court_check,
        court_checked_by_user_id: pkg.court_checked_by_user_id,
        court_checked_by_name: lookup(pkg.court_checked_by_user_id),
        court_checked_at: pkg.court_checked_at,
        case_unresolved_handoff,
        revision: pkg.revision,
        created_at: pkg.created_at,
        updated_at: pkg.updated_at,
    }
}

fn case_instance_label(instance: Option<&str>) -> &'static str {
    match instance.map(str::trim) {
        Some("first") => "1º grau",
        Some("second") => "2º grau",
        Some("superior") => "Tribunal superior",
        _ => "Não informada",
    }
}

async fn load_attachments(user: &User, firm_id: i64, package_id: i64) -> laravel::Result<Vec<AttachmentView>> {
    let rows = FilingPackageAttachment::query()
        .filter(
            FilingPackageAttachment::firm_id.eq(firm_id) & FilingPackageAttachment::filing_package_id.eq(package_id),
        )
        .order_by(FilingPackageAttachment::position.asc())
        .order_by(FilingPackageAttachment::id.asc())
        .get()
        .await?;
    let docs = load_attachment_docs(firm_id, &rows).await?;
    let mut views = Vec::with_capacity(rows.len());
    for row in rows {
        let visible = match docs.get(&row.vault_document_id) {
            Some(doc) => doc.is_visible_to(user).await?,
            None => false,
        };
        let label = if visible {
            row.resolved_label()
        } else {
            SEALED_ATTACHMENT_PLACEHOLDER.to_string()
        };
        views.push(AttachmentView {
            id: row.id,
            vault_document_id: row.vault_document_id,
            role_label: attachment_role_label(&row.role),
            role: row.role,
            position: row.position,
            label,
            document_sha256: row.document_sha256,
            size_bytes: row.size_bytes,
            mime_type: row.mime_type,
            created_at: row.created_at,
        });
    }
    Ok(views)
}

async fn load_attachment_docs(
    firm_id: i64,
    rows: &[FilingPackageAttachment],
) -> laravel::Result<HashMap<i64, VaultDocument>> {
    let doc_ids: Vec<i64> = rows.iter().map(|r| r.vault_document_id).collect();
    if doc_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let docs = VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.is_in(doc_ids))
        .get()
        .await?;
    Ok(docs.into_iter().map(|d| (d.id, d)).collect())
}

async fn load_attempts(firm_id: i64, package_id: i64) -> laravel::Result<Vec<AttemptView>> {
    let rows = FilingAttempt::query()
        .filter(FilingAttempt::firm_id.eq(firm_id) & FilingAttempt::filing_package_id.eq(package_id))
        .order_by(FilingAttempt::created_at.desc())
        .order_by(FilingAttempt::id.desc())
        .get()
        .await?;
    let names = load_user_names(rows.iter().filter_map(|r| r.actor_user_id)).await?;
    Ok(rows
        .into_iter()
        .map(|row| AttemptView {
            id: row.id,
            filer_channel: row.filer_channel,
            actor_name: row.actor_user_id.and_then(|id| names.get(&id).cloned()),
            actor_user_id: row.actor_user_id,
            status: row.status,
            error_code: row.error_code,
            receipt_sha256: row.receipt_sha256,
            created_at: row.created_at,
        })
        .collect())
}

async fn load_linked_deadline(
    firm_id: i64,
    case_id: i64,
    deadline_id: Option<i64>,
) -> laravel::Result<Option<LinkedDeadlineView>> {
    let Some(id) = deadline_id else {
        return Ok(None);
    };
    let deadline = Deadline::query()
        .filter(Deadline::id.eq(id) & Deadline::firm_id.eq(firm_id) & Deadline::legal_case_id.eq(case_id))
        .first()
        .await?;
    Ok(deadline.map(|d| {
        let wf = d.workflow();
        LinkedDeadlineView {
            id: d.id,
            title: d.title,
            fatal_deadline: d.fatal_deadline,
            soft_deadline: d.soft_deadline,
            workflow_status: wf.as_str(),
            workflow_label: wf.label(),
        }
    }))
}

async fn load_available_documents(user: &User, legal_case: &LegalCase) -> laravel::Result<Vec<AvailableDocumentView>> {
    let docs = VaultDocument::query()
        .filter(
            VaultDocument::firm_id.eq(legal_case.firm_id)
                & VaultDocument::deleted_at.is_null()
                & VaultDocument::erased_at.is_null()
                & (VaultDocument::legal_case_id.eq(Some(legal_case.id)) | VaultDocument::legal_case_id.is_null()),
        )
        .order_by(VaultDocument::created_at.desc())
        .limit(100)
        .get()
        .await?;
    let mut visible = Vec::new();
    for doc in docs {
        if doc.is_visible_to(user).await? {
            let title = vault::title(&doc).unwrap_or_else(|_| "Documento".to_string());
            visible.push(AvailableDocumentView {
                id: doc.id,
                title,
                kind: doc.kind,
                mime_type: doc.mime_type,
                size_bytes: doc.size_bytes,
            });
        }
    }
    Ok(visible)
}

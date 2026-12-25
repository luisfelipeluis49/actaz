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
use crate::support::pseudonym::readable_name;

#[laravel::query]
pub struct VaultFilterQuery {
    pub lifecycle_state: Option<String>,
    /// One document alone, as the search opens it.
    pub documento: Option<i64>,
}

impl VaultFilterQuery {
    fn selected_state(&self) -> Option<String> {
        self.lifecycle_state
            .as_deref()
            .map(str::trim)
            .filter(|s| LIFECYCLE_STATES.contains(s))
            .map(str::to_string)
    }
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
struct DigitizationRow {
    document_origin: String,
    digitized_at: Option<civil::Date>,
    digitized_by_name: Option<String>,
    digitization_document_type: Option<String>,
    digitization_process: Option<String>,
}

impl DigitizationRow {
    fn of(document: &VaultDocument) -> Self {
        Self {
            document_origin: document.document_origin.clone(),
            digitized_at: document.digitized_at,
            digitized_by_name: document
                .digitized_by_name_encrypted
                .as_ref()
                .map(|v| v.as_str().to_string()),
            digitization_document_type: document.digitization_document_type.clone(),
            digitization_process: document
                .digitization_process_encrypted
                .as_ref()
                .map(|v| v.as_str().to_string()),
        }
    }
}

#[derive(Serialize)]
struct CustodyRow {
    last_integrity_check_at: Option<laravel::time::Timestamp>,
    last_integrity_status: Option<String>,
    retention_ends_on: Option<civil::Date>,
    legal_hold: bool,
    legal_hold_reason: Option<String>,
}

impl CustodyRow {
    fn of(document: &VaultDocument) -> Self {
        Self {
            last_integrity_check_at: document.last_integrity_check_at,
            last_integrity_status: document.last_integrity_status.clone(),
            retention_ends_on: document.retention_ends_on,
            legal_hold: document.legal_hold,
            legal_hold_reason: document
                .legal_hold_reason_encrypted
                .as_ref()
                .map(|v| v.as_str().to_string()),
        }
    }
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
    #[serde(flatten)]
    digitization: DigitizationRow,
    #[serde(flatten)]
    custody: CustodyRow,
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
    let selected_lifecycle_state = filters.selected_state();
    let documents = visible_documents(&user, ctx.firm.id, &filters).await?;
    let rows_ctx = row_context(&user, ctx.firm.id).await?;
    let (rows, disclosures) = visible_rows(&rows_ctx, documents).await?;
    let cases = case_options(&user, ctx.firm.id).await?;
    let contacts = contact_options(&user, ctx.firm.id).await?;
    disclosures.record(ctx.firm.id, user.id).await?;
    let can_manage = VaultDocumentPolicy::upload(&user, &ctx.firm.id).await;
    let can_dispose = VaultDocumentPolicy::dispose(&user, &ctx.firm.id).await;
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
            selected_document => filters.documento,
            can_manage => can_manage,
            can_manage_lifecycle => rows_ctx.can_manage_lifecycle,
            can_dispose => can_dispose,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn row_context(user: &User, firm_id: i64) -> laravel::Result<RowContext<'_>> {
    Ok(RowContext {
        user,
        firm_id,
        can_manage_lifecycle: VaultDocumentPolicy::manage_lifecycle(user, &firm_id).await,
        firm_requires_review: FirmSecurityPolicy::require_document_review_for_firm(firm_id).await?,
    })
}

async fn visible_documents(
    user: &User,
    firm_id: i64,
    filters: &VaultFilterQuery,
) -> laravel::Result<Vec<VaultDocument>> {
    let mut query = VaultDocument::query().filter(
        VaultDocument::firm_id.eq(firm_id)
            & VaultDocument::deleted_at.is_null()
            & (VaultDocument::legal_case_id.is_null()
                | VaultDocument::legal_case_id.is_in(
                    LegalCase::query()
                        .filter(LegalCase::disclosure_visibility(user.id, firm_id))
                        .select_column(LegalCase::id),
                )),
    );
    if let Some(state) = filters.selected_state() {
        query = query.filter(VaultDocument::lifecycle_state.eq(state));
    }
    if let Some(id) = filters.documento {
        query = query.filter(VaultDocument::id.eq(id));
    }
    query.order_by(VaultDocument::id.desc()).limit(100).get().await
}

pub(super) async fn load_viewable_case(
    user: &User,
    firm_id: i64,
    case_id: Option<i64>,
) -> laravel::Result<Option<LegalCase>> {
    let Some(case_id) = case_id else {
        return Ok(None);
    };
    let case = LegalCase::query()
        .filter(LegalCase::id.eq(case_id) & LegalCase::visible_to(user.id, firm_id))
        .first()
        .await?;
    match case {
        Some(case) if LegalCasePolicy::view(user, &case).await => Ok(Some(case)),
        _ => Ok(None),
    }
}

struct RowContext<'a> {
    user: &'a User,
    firm_id: i64,
    can_manage_lifecycle: bool,
    firm_requires_review: bool,
}

#[derive(Default)]
pub(super) struct Disclosures {
    documents: Vec<i64>,
    sealed_cases: HashSet<i64>,
}

impl Disclosures {
    /// Notes that the document, and the sealed case it belongs to, was shown.
    pub(super) fn add(&mut self, document_id: i64, legal_case: Option<&LegalCase>) {
        self.documents.push(document_id);
        if let Some(legal_case) = legal_case.filter(|c| c.is_sealed) {
            self.sealed_cases.insert(legal_case.id);
        }
    }

    pub(super) async fn record(self, firm_id: i64, user_id: i64) -> laravel::Result<()> {
        for document_id in self.documents {
            VaultAccessLog::record(firm_id, document_id, user_id, "view").await?;
        }
        for case_id in self.sealed_cases {
            SealedCaseView::record_disclosure(firm_id, case_id, user_id, SURFACE_VAULT).await?;
        }
        Ok(())
    }
}

async fn visible_rows(
    rc: &RowContext<'_>,
    documents: Vec<VaultDocument>,
) -> laravel::Result<(Vec<DocumentRow>, Disclosures)> {
    let mut rows = Vec::with_capacity(documents.len());
    let mut disclosures = Disclosures::default();
    for document in documents {
        let legal_case = load_viewable_case(rc.user, rc.firm_id, document.legal_case_id).await?;
        if !document_row_is_visible(document.legal_case_id, legal_case.as_ref())
            || !document.is_visible_to(rc.user).await?
        {
            continue;
        }
        disclosures.add(document.id, legal_case.as_ref());
        rows.push(document_row(rc, document, legal_case.as_ref()).await?);
    }
    Ok((rows, disclosures))
}

async fn document_row(
    rc: &RowContext<'_>,
    document: VaultDocument,
    legal_case: Option<&LegalCase>,
) -> laravel::Result<DocumentRow> {
    let case_label = legal_case.map(|c| {
        let text = c.text();
        text.case_number.unwrap_or(text.title)
    });
    let (contact_id, contact_name) = row_contact(rc.user, rc.firm_id, document.contact_id).await?;
    let uploaded_by = resolve_firm_user_name(rc.firm_id, document.uploaded_by_id).await?;
    let eff_review = document.requires_review || rc.firm_requires_review;
    Ok(DocumentRow {
        id: document.id,
        title: vault::title(&document)?,
        kind: Some(document.kind.clone()),
        confidentiality_level: document.confidentiality_level.clone(),
        lifecycle_state: document.lifecycle_state.clone(),
        requires_review: eff_review,
        current_version_number: document.current_version_number,
        revision: document.revision,
        allowed_transitions: allowed_transitions(rc, &document, eff_review),
        digitization: DigitizationRow::of(&document),
        custody: CustodyRow::of(&document),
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
        versions: version_rows(rc.firm_id, document.id).await?,
        lifecycle_logs: lifecycle_log_rows(rc.firm_id, document.id).await?,
    })
}

fn allowed_transitions(rc: &RowContext<'_>, document: &VaultDocument, requires_review: bool) -> Vec<String> {
    if !rc.can_manage_lifecycle {
        return Vec::new();
    }
    ged::allowed_next_states(&document.lifecycle_state, requires_review)
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

async fn row_contact(
    user: &User,
    firm_id: i64,
    contact_id: Option<i64>,
) -> laravel::Result<(Option<i64>, Option<String>)> {
    let Some(id) = contact_id else {
        return Ok((None, None));
    };
    if !ContactPolicy::view_any(user, firm_id).await {
        return Ok((None, Some("Contato restrito".to_string())));
    }
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(id))
        .first()
        .await?;
    Ok(match contact {
        Some(contact) => (Some(id), Some(contact.name)),
        None => (None, None),
    })
}

async fn version_rows(firm_id: i64, document_id: i64) -> laravel::Result<Vec<VersionRow>> {
    let versions_raw = VaultDocumentVersion::query()
        .filter(
            VaultDocumentVersion::firm_id.eq(firm_id)
                & VaultDocumentVersion::document_id.eq(document_id)
                & VaultDocumentVersion::erased_at.is_null(),
        )
        .order_by(VaultDocumentVersion::version_number.desc())
        .get()
        .await?;
    let mut versions = Vec::with_capacity(versions_raw.len());
    for v in versions_raw {
        let uploaded_by = resolve_firm_user_name(firm_id, v.uploaded_by_id).await?;
        versions.push(VersionRow {
            id: v.id,
            version_number: v.version_number,
            mime_type: v.mime_type,
            size_bytes: v.size_bytes,
            sha256: v.sha256,
            uploaded_by,
            change_note: v.change_note_encrypted.map(|n| n.as_str().to_string()),
            restored_from_version_id: v.restored_from_version_id,
            created_at: v.created_at,
        });
    }
    Ok(versions)
}

async fn lifecycle_log_rows(firm_id: i64, document_id: i64) -> laravel::Result<Vec<LifecycleLogRow>> {
    let logs_raw = VaultDocumentLifecycleLog::query()
        .filter(VaultDocumentLifecycleLog::firm_id.eq(firm_id) & VaultDocumentLifecycleLog::document_id.eq(document_id))
        .order_by(VaultDocumentLifecycleLog::id.desc())
        .limit(50)
        .get()
        .await?;
    let mut lifecycle_logs = Vec::with_capacity(logs_raw.len());
    for log in logs_raw {
        let actor = match log.user_id {
            Some(uid) => resolve_firm_user_name(firm_id, Some(uid)).await?,
            None => log.user_pseudonym.as_deref().map(readable_name),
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
    Ok(lifecycle_logs)
}

async fn case_options(user: &User, firm_id: i64) -> laravel::Result<Vec<CaseOption>> {
    let mut cases = Vec::new();
    if !LegalCasePolicy::view_any(user, firm_id).await {
        return Ok(cases);
    }
    let visible_cases = LegalCase::query()
        .filter(LegalCase::visible_to(user.id, firm_id))
        .order_by(LegalCase::id.desc())
        .limit(100)
        .get()
        .await?;
    for legal_case in visible_cases {
        if LegalCasePolicy::view(user, &legal_case).await {
            let text = legal_case.text();
            cases.push(CaseOption {
                id: legal_case.id,
                label: text.case_number.unwrap_or(text.title),
            });
        }
    }
    Ok(cases)
}

async fn contact_options(user: &User, firm_id: i64) -> laravel::Result<Vec<ContactOption>> {
    if !ContactPolicy::view_any(user, firm_id).await {
        return Ok(Vec::new());
    }
    let contacts = Contact::query()
        .filter(Contact::firm_id.eq(firm_id))
        .order_by(Contact::name)
        .limit(100)
        .get()
        .await?;
    Ok(contacts
        .into_iter()
        .map(|contact| ContactOption {
            id: contact.id,
            name: contact.name,
        })
        .collect())
}

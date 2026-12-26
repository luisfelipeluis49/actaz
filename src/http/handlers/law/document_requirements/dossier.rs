use std::collections::HashMap;

use super::{CaseContactOption, CaseVaultOption, DocumentRequirementView, ValidationResultView};
use crate::models::{
    Contact, ContactPolicy, DocumentRequirement, DocumentValidationResult, LegalCase, User, VaultDocument,
    VaultDocumentPolicy, expected_kind_label_pt,
};
use crate::services::vault;
use crate::support::lenient_encrypted::{UNREADABLE_TEXT, shown};

const REQUIREMENTS: &str = "document_requirements";

pub async fn dossier_section(
    user: &User,
    legal_case: &LegalCase,
) -> laravel::Result<(
    Vec<DocumentRequirementView>,
    Vec<CaseContactOption>,
    Vec<CaseVaultOption>,
)> {
    let firm_id = legal_case.firm_id;
    let requirements = DocumentRequirement::query()
        .filter(DocumentRequirement::firm_id.eq(firm_id) & DocumentRequirement::legal_case_id.eq(legal_case.id))
        .order_by(DocumentRequirement::id.asc())
        .get()
        .await?;

    let results_by_req = validation_results_by_requirement(firm_id, &requirements).await?;
    let names = RequirementNames {
        contacts: contact_names(firm_id, &requirements).await?,
        reviewers: reviewer_names(&requirements).await?,
        documents: document_titles(user, firm_id, &requirements).await?,
    };
    let views = requirement_views(requirements, results_by_req, &names);
    let contacts = contact_options(user, legal_case).await?;
    let vault_docs = vault_options(user, legal_case).await?;
    Ok((views, contacts, vault_docs))
}

async fn validation_results_by_requirement(
    firm_id: i64,
    requirements: &[DocumentRequirement],
) -> laravel::Result<HashMap<i64, Vec<ValidationResultView>>> {
    let req_ids: Vec<i64> = requirements.iter().map(|r| r.id).collect();
    if req_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let results = DocumentValidationResult::query()
        .filter(DocumentValidationResult::firm_id.eq(firm_id) & DocumentValidationResult::requirement_id.is_in(req_ids))
        .order_by(DocumentValidationResult::id.desc())
        .get()
        .await?;
    let mut results_by_req: HashMap<i64, Vec<ValidationResultView>> = HashMap::new();
    for res in results {
        results_by_req
            .entry(res.requirement_id)
            .or_default()
            .push(validation_result_view(res));
    }
    Ok(results_by_req)
}

fn validation_result_view(res: DocumentValidationResult) -> ValidationResultView {
    let issues = res.issues().unwrap_or_else(|_| vec![UNREADABLE_TEXT.to_owned()]);
    let summary = res.summary_encrypted.shown("document_validation_results", res.id);
    let detected_kind_label = expected_kind_label_pt(&res.detected_kind);
    ValidationResultView {
        id: res.id,
        vault_document_id: res.vault_document_id,
        outcome: res.outcome,
        detected_kind: res.detected_kind,
        detected_kind_label,
        kind_matches: res.kind_matches,
        legibility: res.legibility,
        detected_issue_date: res.detected_issue_date.map(|d| d.to_string()),
        detected_expiry_date: res.detected_expiry_date.map(|d| d.to_string()),
        age_days: res.age_days,
        within_max_age: res.within_max_age,
        holder_name_matches: res.holder_name_matches,
        completeness: res.completeness,
        confidence: res.confidence,
        issues,
        summary,
        provider: res.provider,
        model: res.model,
        request_id: res.request_id,
        created_at: res.created_at,
    }
}

async fn contact_names(firm_id: i64, requirements: &[DocumentRequirement]) -> laravel::Result<HashMap<i64, String>> {
    let contact_ids: Vec<i64> = requirements.iter().map(|r| r.contact_id).collect();
    if contact_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let contacts = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.is_in(contact_ids))
        .get()
        .await?;
    Ok(contacts.into_iter().map(|c| (c.id, c.name)).collect())
}

async fn reviewer_names(requirements: &[DocumentRequirement]) -> laravel::Result<HashMap<i64, String>> {
    let reviewer_ids: Vec<i64> = requirements.iter().filter_map(|r| r.reviewed_by_id).collect();
    if reviewer_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let users = User::query().filter(User::id.is_in(reviewer_ids)).get().await?;
    Ok(users.into_iter().map(|u| (u.id, u.name)).collect())
}

/// Titles of the linked documents the user may see and that are neither deleted nor erased.
async fn document_titles(
    user: &User,
    firm_id: i64,
    requirements: &[DocumentRequirement],
) -> laravel::Result<HashMap<i64, String>> {
    let doc_ids: Vec<i64> = requirements.iter().filter_map(|r| r.vault_document_id).collect();
    let mut doc_titles: HashMap<i64, String> = HashMap::new();
    if doc_ids.is_empty() {
        return Ok(doc_titles);
    }
    let documents = VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.is_in(doc_ids))
        .get()
        .await?;
    for d in documents {
        if d.deleted_at.is_none() && d.erased_at.is_none() && d.is_visible_to(user).await? {
            doc_titles.insert(d.id, document_title(&d));
        }
    }
    Ok(doc_titles)
}

fn document_title(document: &VaultDocument) -> String {
    vault::shown_title(document)
}

struct RequirementNames {
    contacts: HashMap<i64, String>,
    reviewers: HashMap<i64, String>,
    documents: HashMap<i64, String>,
}

fn requirement_views(
    requirements: Vec<DocumentRequirement>,
    mut results_by_req: HashMap<i64, Vec<ValidationResultView>>,
    names: &RequirementNames,
) -> Vec<DocumentRequirementView> {
    let mut views = Vec::with_capacity(requirements.len());
    for req in requirements {
        let mut history = results_by_req.remove(&req.id).unwrap_or_default();
        let latest_result = if history.is_empty() {
            None
        } else {
            Some(history.remove(0))
        };
        views.push(requirement_view(req, latest_result, history, names));
    }
    views
}

fn requirement_view(
    req: DocumentRequirement,
    latest_result: Option<ValidationResultView>,
    history: Vec<ValidationResultView>,
    names: &RequirementNames,
) -> DocumentRequirementView {
    // The panel of the portal fills its form with these two: a text that cannot be read is an empty field there.
    let instruction = req.portal_instruction_encrypted.read(REQUIREMENTS, req.id);
    let message = req.portal_client_message_encrypted.read(REQUIREMENTS, req.id);
    DocumentRequirementView {
        id: req.id,
        label: shown(&req.label_encrypted, REQUIREMENTS, req.id),
        label_unreadable: req.label_encrypted.is_unreadable(),
        expected_kind_label: expected_kind_label_pt(&req.expected_kind),
        expected_kind: req.expected_kind,
        max_age_days: req.max_age_days,
        status: req.status,
        manual_validation: req.manual_validation,
        contact_id: req.contact_id,
        contact_name: names.contacts.get(&req.contact_id).cloned(),
        vault_document_id: req.vault_document_id,
        vault_document_title: req.vault_document_id.and_then(|id| names.documents.get(&id).cloned()),
        reviewed_by_name: req.reviewed_by_id.and_then(|id| names.reviewers.get(&id).cloned()),
        reviewed_at: req.reviewed_at,
        review_notes: req.review_notes_encrypted.shown(REQUIREMENTS, req.id),
        latest_result,
        history,
        portal_requested: req.portal_requested,
        portal_instruction: instruction.ok().flatten().cloned(),
        portal_instruction_unreadable: req.portal_instruction_encrypted.is_unreadable(),
        portal_due_on: req.portal_due_on,
        portal_client_message: message.ok().flatten().cloned(),
        portal_client_message_unreadable: req.portal_client_message_encrypted.is_unreadable(),
    }
}

async fn contact_options(user: &User, legal_case: &LegalCase) -> laravel::Result<Vec<CaseContactOption>> {
    let firm_id = legal_case.firm_id;
    let query = if ContactPolicy::view_any(user, firm_id).await {
        Contact::query()
            .filter(Contact::firm_id.eq(firm_id))
            .order_by(Contact::name)
            .limit(100)
    } else if let Some(cid) = legal_case.contact_id {
        Contact::query().filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(cid))
    } else {
        return Ok(Vec::new());
    };
    let contacts = query.get().await?;
    Ok(contacts
        .into_iter()
        .map(|c| CaseContactOption { id: c.id, name: c.name })
        .collect())
}

async fn vault_options(user: &User, legal_case: &LegalCase) -> laravel::Result<Vec<CaseVaultOption>> {
    let firm_id = legal_case.firm_id;
    if !VaultDocumentPolicy::view(user, &firm_id).await {
        return Ok(Vec::new());
    }
    let raw_docs = VaultDocument::query()
        .filter(
            VaultDocument::firm_id.eq(firm_id)
                & VaultDocument::deleted_at.is_null()
                & VaultDocument::erased_at.is_null()
                & (VaultDocument::legal_case_id.eq(Some(legal_case.id)) | VaultDocument::legal_case_id.is_null()),
        )
        .order_by(VaultDocument::id.desc())
        .limit(100)
        .get()
        .await?;
    let mut out = Vec::new();
    for d in raw_docs {
        if d.is_visible_to(user).await? {
            out.push(CaseVaultOption {
                id: d.id,
                title: document_title(&d),
                mime_type: d.mime_type,
            });
        }
    }
    Ok(out)
}

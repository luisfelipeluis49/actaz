use std::collections::HashMap;

use super::{CaseContactOption, CaseVaultOption, DocumentRequirementView, ValidationResultView};
use crate::models::{
    Contact, ContactPolicy, DocumentRequirement, DocumentValidationResult, LegalCase, User, VaultDocument,
    VaultDocumentPolicy, expected_kind_label_pt,
};
use crate::services::vault;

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

    let req_ids: Vec<i64> = requirements.iter().map(|r| r.id).collect();
    let results = if req_ids.is_empty() {
        Vec::new()
    } else {
        DocumentValidationResult::query()
            .filter(
                DocumentValidationResult::firm_id.eq(firm_id) & DocumentValidationResult::requirement_id.is_in(req_ids),
            )
            .order_by(DocumentValidationResult::id.desc())
            .get()
            .await?
    };

    let mut results_by_req: HashMap<i64, Vec<ValidationResultView>> = HashMap::new();
    for res in results {
        let issues: Vec<String> = serde_json::from_str(res.issues_json_encrypted.as_str()).unwrap_or_default();
        let summary = res.summary_encrypted.as_ref().map(|s| s.as_str().to_string());
        let detected_kind_label = expected_kind_label_pt(&res.detected_kind);
        results_by_req
            .entry(res.requirement_id)
            .or_default()
            .push(ValidationResultView {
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
            });
    }

    let contact_ids: Vec<i64> = requirements.iter().map(|r| r.contact_id).collect();
    let mut contact_names: HashMap<i64, String> = HashMap::new();
    if !contact_ids.is_empty() {
        for c in Contact::query()
            .filter(Contact::firm_id.eq(firm_id) & Contact::id.is_in(contact_ids))
            .get()
            .await?
        {
            contact_names.insert(c.id, c.name);
        }
    }

    let reviewer_ids: Vec<i64> = requirements.iter().filter_map(|r| r.reviewed_by_id).collect();
    let mut reviewer_names: HashMap<i64, String> = HashMap::new();
    if !reviewer_ids.is_empty() {
        for u in User::query().filter(User::id.is_in(reviewer_ids)).get().await? {
            reviewer_names.insert(u.id, u.name);
        }
    }

    let doc_ids: Vec<i64> = requirements.iter().filter_map(|r| r.vault_document_id).collect();
    let mut doc_titles: HashMap<i64, String> = HashMap::new();
    if !doc_ids.is_empty() {
        for d in VaultDocument::query()
            .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.is_in(doc_ids))
            .get()
            .await?
        {
            if d.deleted_at.is_none() && d.erased_at.is_none() && d.is_visible_to(user).await? {
                let title = vault::title(&d).unwrap_or_else(|_| format!("Documento #{}", d.id));
                doc_titles.insert(d.id, title);
            }
        }
    }

    let mut views = Vec::with_capacity(requirements.len());
    for req in requirements {
        let mut history = results_by_req.remove(&req.id).unwrap_or_default();
        let latest_result = if history.is_empty() {
            None
        } else {
            Some(history.remove(0))
        };
        views.push(DocumentRequirementView {
            id: req.id,
            label: req.label_encrypted.as_str().to_string(),
            expected_kind_label: expected_kind_label_pt(&req.expected_kind),
            expected_kind: req.expected_kind,
            max_age_days: req.max_age_days,
            status: req.status,
            manual_validation: req.manual_validation,
            contact_id: req.contact_id,
            contact_name: contact_names.get(&req.contact_id).cloned(),
            vault_document_id: req.vault_document_id,
            vault_document_title: req.vault_document_id.and_then(|id| doc_titles.get(&id).cloned()),
            reviewed_by_name: req.reviewed_by_id.and_then(|id| reviewer_names.get(&id).cloned()),
            reviewed_at: req.reviewed_at,
            review_notes: req.review_notes_encrypted.as_ref().map(|n| n.as_str().to_string()),
            latest_result,
            history,
            portal_requested: req.portal_requested,
            portal_instruction: req
                .portal_instruction_encrypted
                .as_ref()
                .map(|v| v.as_str().to_string()),
            portal_due_on: req.portal_due_on,
            portal_client_message: req
                .portal_client_message_encrypted
                .as_ref()
                .map(|v| v.as_str().to_string()),
        });
    }

    let contacts = if ContactPolicy::view_any(user, firm_id).await {
        Contact::query()
            .filter(Contact::firm_id.eq(firm_id))
            .order_by(Contact::name)
            .limit(100)
            .get()
            .await?
            .into_iter()
            .map(|c| CaseContactOption { id: c.id, name: c.name })
            .collect()
    } else if let Some(cid) = legal_case.contact_id {
        Contact::query()
            .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(cid))
            .get()
            .await?
            .into_iter()
            .map(|c| CaseContactOption { id: c.id, name: c.name })
            .collect()
    } else {
        Vec::new()
    };

    let vault_docs = if VaultDocumentPolicy::view(user, &firm_id).await {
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
                    title: vault::title(&d).unwrap_or_else(|_| format!("Documento #{}", d.id)),
                    mime_type: d.mime_type,
                });
            }
        }
        out
    } else {
        Vec::new()
    };

    Ok((views, contacts, vault_docs))
}

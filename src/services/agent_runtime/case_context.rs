//! Single case-context accessor for all ERP agent tools (#52, AGENTS.md §5.3).
//!
//! All case reads in `agent_runtime` MUST go through [`resolve_case`]. Sealed cases
//! (`is_sealed = true`) never expose their text, linked deadlines, publications,
//! financial records, or vault documents to the LLM or stored agent transcripts.

use std::collections::{HashMap, HashSet};

use laravel::auth::Authorizable;
use serde::Serialize;

use crate::models::{
    AgentToolCallCase, Deadline, DocumentRequirement, LegalCase, LegalCasePolicy, PortalAccess, Publication, User,
    expected_kind_label_pt,
};

pub const SEALED_PLACEHOLDER: &str = "Processo restrito";

#[derive(Clone, Debug, Serialize)]
pub struct OpenCase {
    pub id: i64,
    pub firm_id: i64,
    pub title: String,
    pub case_number: Option<String>,
    pub status: String,
    pub case_type: String,
    pub practice_area: Option<String>,
    pub court: Option<String>,
    pub court_unit: Option<String>,
    pub district: Option<String>,
    pub state: Option<String>,
    pub phase: Option<String>,
    pub subject: Option<String>,
    pub opposing_party: Option<String>,
    pub description: Option<String>,
    pub contracted_fee_cents: Option<i64>,
    pub currency: String,
    pub cause_value_cents: Option<i64>,
    pub opened_on: Option<String>,
    pub closed_on: Option<String>,
}

#[derive(Clone, Debug)]
pub enum CaseAccess {
    Open(Box<OpenCase>),
    Sealed { id: i64 },
    NotFound,
}

#[derive(Clone, Debug, Serialize)]
pub struct CasePickerItem {
    pub id: i64,
    pub label: String,
    pub is_sealed: bool,
}

pub async fn can_view_cases(user: &User, firm_id: i64) -> bool {
    LegalCasePolicy::view_any(user, firm_id).await
}

/// Returns `true` if any case linked to or touched by a run (`session_case_id`, `run_case_id`,
/// `agent_tool_call_cases`, or `proposal_case_ids`) is no longer `CaseAccess::Open` for `user`.
pub async fn run_has_inaccessible_case(
    user: &User,
    firm_id: i64,
    session_case_id: Option<i64>,
    run_case_id: Option<i64>,
    run_id: i64,
    proposal_case_ids: &[i64],
    cache: &mut HashMap<i64, bool>,
) -> laravel::Result<bool> {
    let touched_cases = AgentToolCallCase::query()
        .filter(AgentToolCallCase::firm_id.eq(firm_id) & AgentToolCallCase::run_id.eq(run_id))
        .get()
        .await?;

    let mut linked_case_ids: HashSet<i64> = HashSet::new();
    if let Some(cid) = session_case_id {
        linked_case_ids.insert(cid);
    }
    if let Some(cid) = run_case_id {
        linked_case_ids.insert(cid);
    }
    for tc in &touched_cases {
        linked_case_ids.insert(tc.legal_case_id);
    }
    for &cid in proposal_case_ids {
        linked_case_ids.insert(cid);
    }

    for cid in linked_case_ids {
        let allowed = if let Some(&cached) = cache.get(&cid) {
            cached
        } else {
            let ok = matches!(resolve_case(user, firm_id, cid).await?, CaseAccess::Open(_));
            cache.insert(cid, ok);
            ok
        };
        if !allowed {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Resolves a case for `user` in `firm_id` through `LegalCase::visible_to` and `LegalCasePolicy::view`.
/// Cross-firm, missing, or hidden cases return [`CaseAccess::NotFound`].
/// Sealed cases return [`CaseAccess::Sealed`] without reading encrypted or plain case text.
pub async fn resolve_case(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<CaseAccess> {
    Box::pin(async move {
        let Some(legal_case) = LegalCase::query()
            .filter(LegalCase::id.eq(case_id) & LegalCase::visible_to(user.id, firm_id))
            .first()
            .await?
        else {
            return Ok(CaseAccess::NotFound);
        };

        if !user.can(LegalCasePolicy::view, &legal_case).await? {
            return Ok(CaseAccess::NotFound);
        }

        if legal_case.is_sealed {
            return Ok(CaseAccess::Sealed { id: legal_case.id });
        }

        let text = legal_case.text();
        Ok(CaseAccess::Open(Box::new(OpenCase {
            id: legal_case.id,
            firm_id: legal_case.firm_id,
            title: text.title,
            case_number: text.case_number,
            status: legal_case.status,
            case_type: legal_case.case_type,
            practice_area: legal_case.practice_area,
            court: legal_case.court,
            court_unit: legal_case.court_unit,
            district: legal_case.district,
            state: legal_case.state,
            phase: legal_case.phase,
            subject: text.subject,
            opposing_party: text.opposing_party,
            description: text.description,
            contracted_fee_cents: legal_case.contracted_fee_cents,
            currency: legal_case.currency,
            cause_value_cents: legal_case.cause_value_cents,
            opened_on: legal_case.opened_on.map(|d| d.to_string()),
            closed_on: legal_case.closed_on.map(|d| d.to_string()),
        })))
    })
    .await
}

/// Resolves a case for a portal-originated operation without a staff `User`.
/// Sealed cases always return `CaseAccess::Sealed`; non-portal-enabled cases return `CaseAccess::NotFound`.
pub async fn resolve_case_for_portal(firm_id: i64, case_id: i64) -> laravel::Result<CaseAccess> {
    Box::pin(async move {
        let Some(legal_case) = LegalCase::query()
            .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.eq(case_id))
            .first()
            .await?
        else {
            return Ok(CaseAccess::NotFound);
        };

        if legal_case.is_sealed {
            return Ok(CaseAccess::Sealed { id: legal_case.id });
        }

        if !legal_case.portal_enabled {
            return Ok(CaseAccess::NotFound);
        }

        let text = legal_case.text();
        Ok(CaseAccess::Open(Box::new(OpenCase {
            id: legal_case.id,
            firm_id: legal_case.firm_id,
            title: text.title,
            case_number: text.case_number,
            status: legal_case.status,
            case_type: legal_case.case_type,
            practice_area: legal_case.practice_area,
            court: legal_case.court,
            court_unit: legal_case.court_unit,
            district: legal_case.district,
            state: legal_case.state,
            phase: legal_case.phase,
            subject: text.subject,
            opposing_party: text.opposing_party,
            description: text.description,
            contracted_fee_cents: legal_case.contracted_fee_cents,
            currency: legal_case.currency,
            cause_value_cents: legal_case.cause_value_cents,
            opened_on: legal_case.opened_on.map(|d| d.to_string()),
            closed_on: legal_case.closed_on.map(|d| d.to_string()),
        })))
    })
    .await
}

#[derive(Clone, Debug, Serialize)]
pub struct PortalVisibleMovement {
    pub id: i64,
    pub availability_date: String,
    pub summary: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PortalVisibleDeadline {
    pub id: i64,
    pub title: String,
    pub kind: String,
    pub soft_deadline: Option<String>,
    pub fatal_deadline: String,
    pub completed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct PortalVisibleDocumentRequest {
    pub id: i64,
    pub label: String,
    pub expected_kind_label: String,
    pub instruction: Option<String>,
    pub due_on: Option<String>,
    pub status: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PortalVisibleCase {
    pub id: i64,
    pub title: String,
    pub case_number: Option<String>,
    pub status: String,
    pub court: Option<String>,
    pub portal_status_summary: Option<String>,
    pub movements: Vec<PortalVisibleMovement>,
    pub deadlines: Vec<PortalVisibleDeadline>,
    pub open_document_requests: Vec<PortalVisibleDocumentRequest>,
}

/// Loads ONLY portal-enabled, non-sealed cases and curated portal-visible items for `contact_id` (#61, ADR 0058).
/// Sealed cases (`is_sealed = true`) and non-portal-enabled cases are never returned.
pub async fn load_portal_visible_cases_for_contact(
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<Vec<PortalVisibleCase>> {
    Box::pin(async move {
        let access = PortalAccess::find_for_contact(firm_id, contact_id).await?;
        if !access.is_some_and(|a| a.is_login_allowed()) {
            return Ok(Vec::new());
        }

        let cases = LegalCase::query()
            .filter(
                LegalCase::firm_id.eq(firm_id)
                    & LegalCase::contact_id.eq(Some(contact_id))
                    & LegalCase::portal_enabled.eq(true)
                    & LegalCase::is_sealed.eq(false),
            )
            .order_by(LegalCase::updated_at.desc())
            .order_by(LegalCase::id.desc())
            .limit(20)
            .get()
            .await?;

        let mut out = Vec::with_capacity(cases.len());
        for legal_case in cases {
            // Defense in depth: never read text if sealed or portal disabled.
            if legal_case.is_sealed || !legal_case.portal_enabled {
                continue;
            }
            let text = legal_case.text();
            let movements = Publication::query()
                .filter(
                    Publication::firm_id.eq(firm_id)
                        & Publication::legal_case_id.eq(Some(legal_case.id))
                        & Publication::portal_visible.eq(true)
                        & Publication::portal_summary_approved_at.is_not_null()
                        & Publication::portal_summary_encrypted.is_not_null(),
                )
                .order_by(Publication::availability_date.desc())
                .order_by(Publication::id.desc())
                .limit(10)
                .get()
                .await?
                .into_iter()
                .filter_map(|p| {
                    let summary = p.portal_summary_encrypted.as_ref()?.as_str().to_string();
                    Some(PortalVisibleMovement {
                        id: p.id,
                        availability_date: p.availability_date.to_string(),
                        summary,
                    })
                })
                .collect();

            let deadlines = Deadline::query()
                .filter(
                    Deadline::firm_id.eq(firm_id)
                        & Deadline::legal_case_id.eq(legal_case.id)
                        & Deadline::portal_visible.eq(true)
                        & Deadline::cancelled_at.is_null(),
                )
                .order_by(Deadline::fatal_deadline.asc())
                .order_by(Deadline::id.asc())
                .limit(10)
                .get()
                .await?
                .into_iter()
                .map(|d| PortalVisibleDeadline {
                    id: d.id,
                    title: d.title,
                    kind: d.kind,
                    soft_deadline: Some(d.soft_deadline.to_string()),
                    fatal_deadline: d.fatal_deadline.to_string(),
                    completed: d.completed_at.is_some(),
                })
                .collect();

            let open_document_requests = DocumentRequirement::query()
                .filter(
                    DocumentRequirement::firm_id.eq(firm_id)
                        & DocumentRequirement::legal_case_id.eq(legal_case.id)
                        & DocumentRequirement::contact_id.eq(contact_id)
                        & DocumentRequirement::portal_requested.eq(true)
                        & DocumentRequirement::status.is_in(vec!["pendente", "requer_atencao", "recusado"]),
                )
                .order_by(DocumentRequirement::id.desc())
                .limit(10)
                .get()
                .await?
                .into_iter()
                .map(|r| PortalVisibleDocumentRequest {
                    id: r.id,
                    label: r.label_encrypted.as_str().to_string(),
                    expected_kind_label: expected_kind_label_pt(&r.expected_kind).to_string(),
                    instruction: r.portal_instruction_encrypted.as_ref().map(|i| i.as_str().to_string()),
                    due_on: r.portal_due_on.map(|d| d.to_string()),
                    status: r.status,
                })
                .collect();

            out.push(PortalVisibleCase {
                id: legal_case.id,
                title: text.title,
                case_number: text.case_number,
                status: legal_case.status,
                court: legal_case.court,
                portal_status_summary: legal_case
                    .portal_status_summary_encrypted
                    .as_ref()
                    .map(|s| s.as_str().to_string()),
                movements,
                deadlines,
                open_document_requests,
            });
        }
        Ok(out)
    })
    .await
}

/// Lists cases visible to `user` in `firm_id` for the Assistente session form selector.
pub async fn list_visible_cases_for_picker(user: &User, firm_id: i64) -> laravel::Result<Vec<CasePickerItem>> {
    if !LegalCasePolicy::view_any(user, firm_id).await {
        return Ok(Vec::new());
    }

    let cases = LegalCase::query()
        .filter(LegalCase::visible_to(user.id, firm_id))
        .order_by(LegalCase::updated_at.desc())
        .limit(100)
        .get()
        .await?;

    Ok(cases
        .into_iter()
        .map(|legal_case| {
            if legal_case.is_sealed {
                CasePickerItem {
                    id: legal_case.id,
                    label: format!("{SEALED_PLACEHOLDER} (#{})", legal_case.id),
                    is_sealed: true,
                }
            } else {
                let text = legal_case.text();
                let label = match text.case_number {
                    Some(number) if !number.trim().is_empty() => format!("{} ({number})", text.title),
                    _ => text.title,
                };
                CasePickerItem {
                    id: legal_case.id,
                    label,
                    is_sealed: false,
                }
            }
        })
        .collect())
}

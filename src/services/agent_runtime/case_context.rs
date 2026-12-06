//! Single case-context accessor for all ERP agent tools (#52, AGENTS.md §5.3).
//!
//! All case reads in `agent_runtime` MUST go through [`resolve_case`]. Sealed cases
//! (`is_sealed = true`) never expose their text, linked deadlines, publications,
//! financial records, or vault documents to the LLM or stored agent transcripts.

use std::collections::{HashMap, HashSet};

use laravel::auth::Authorizable;
use serde::Serialize;

use crate::models::{AgentToolCallCase, LegalCase, LegalCasePolicy, User};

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

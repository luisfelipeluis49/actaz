//! Single case-context accessor for all ERP agent tools (#52, AGENTS.md §5.3).
//!
//! All case reads in `agent_runtime` MUST go through [`resolve_case`]. Sealed cases
//! (`is_sealed = true`) never expose their text, linked deadlines, publications,
//! financial records, or vault documents to the LLM or stored agent transcripts.

use std::collections::HashSet;

use laravel::auth::Authorizable;
use serde::Serialize;

use crate::models::{
    Deadline, DocumentRequirement, LegalCase, LegalCasePolicy, PortalAccess, Publication, User, expected_kind_label_pt,
};
use crate::services::criminal_recount;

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

impl CasePickerItem {
    /// Only for a case the user may see. A sealed one gets the placeholder label.
    pub(crate) fn new(legal_case: &LegalCase) -> Self {
        if legal_case.is_sealed {
            return Self::restricted(legal_case.id);
        }
        let text = legal_case.text();
        let label = match text.case_number {
            Some(number) if !number.trim().is_empty() => format!("{} ({number})", text.title),
            _ => text.title,
        };
        Self {
            id: legal_case.id,
            label,
            is_sealed: false,
        }
    }

    pub(crate) fn restricted(case_id: i64) -> Self {
        Self {
            id: case_id,
            label: format!("{SEALED_PLACEHOLDER} (#{case_id})"),
            is_sealed: true,
        }
    }
}

/// The deadlines among these that count business days in a criminal case (#519): the list of the Prazos page.
pub async fn civil_counts_in_criminal_cases(
    user: &User,
    firm_id: i64,
    deadlines: &[Deadline],
) -> laravel::Result<HashSet<i64>> {
    let ids = deadlines.iter().map(|deadline| deadline.id).collect();
    criminal_recount::among_civil_counts_in_criminal_cases(user.id, firm_id, ids).await
}

pub async fn can_view_cases(user: &User, firm_id: i64) -> bool {
    LegalCasePolicy::view_any(user, firm_id).await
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

        Ok(open_case(legal_case))
    })
    .await
}

fn open_case(legal_case: LegalCase) -> CaseAccess {
    let text = legal_case.text();
    CaseAccess::Open(Box::new(OpenCase {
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
    }))
}

/// A case found by [`search_cases`]. `contact_id` (the client) is set only for an open case.
pub struct CaseMatch {
    pub access: CaseAccess,
    pub contact_id: Option<i64>,
}

/// Visible cases that match `term` by the case list's own search rule (title, number, subject, client), newest change
/// first. The caller checks `law.cases.view`.
///
/// A sealed case matches only by its exact CNJ number. Found by a title or a client's name, even a bare "restricted"
/// would tell the model that this person has a sealed case (AGENTS.md §5.3).
pub async fn search_cases(
    user: &User,
    firm_id: i64,
    term: &str,
    status: Option<&str>,
    limit: u64,
) -> laravel::Result<Vec<CaseMatch>> {
    search_cases_with_mode(user, firm_id, term, status, limit, true).await
}

/// Searches strictly non-sealed visible cases (used by MCP, #397): sealed cases never match, even by exact CNJ.
pub async fn search_open_cases(
    user: &User,
    firm_id: i64,
    term: &str,
    status: Option<&str>,
    limit: u64,
) -> laravel::Result<Vec<CaseMatch>> {
    search_cases_with_mode(user, firm_id, term, status, limit, false).await
}

async fn search_cases_with_mode(
    user: &User,
    firm_id: i64,
    term: &str,
    status: Option<&str>,
    limit: u64,
    include_sealed_cnj: bool,
) -> laravel::Result<Vec<CaseMatch>> {
    let by_text = crate::models::legal_case::search_condition(firm_id, term)?;
    let mut matches = LegalCase::is_sealed.eq(false) & by_text;
    if include_sealed_cnj && let Ok(number) = crate::support::cnj::CnjNumber::parse(term) {
        matches |= LegalCase::cnj_condition(firm_id, &number)?;
    }
    let cases = LegalCase::query()
        .filter(LegalCase::visible_to(user.id, firm_id))
        .filter(matches)
        .filter(status.map(|status| LegalCase::status.eq(status)))
        .order_by(LegalCase::updated_at.desc())
        .order_by(LegalCase::id.desc())
        .limit(limit)
        .get()
        .await?;
    Ok(cases.into_iter().map(case_match).collect())
}

fn case_match(legal_case: LegalCase) -> CaseMatch {
    if legal_case.is_sealed {
        return CaseMatch {
            access: CaseAccess::Sealed { id: legal_case.id },
            contact_id: None,
        };
    }
    CaseMatch {
        contact_id: legal_case.contact_id,
        access: open_case(legal_case),
    }
}

#[derive(laravel::db::FromRow)]
struct CaseTitleRow {
    id: i64,
    title: String,
    is_sealed: bool,
}

/// The cases `user` may see among `case_ids` (all of the firm's when `None`), each with its title, or `None` when the
/// case is sealed: nothing of a sealed case is read.
///
/// An id has a title here exactly when [`resolve_case`] answers `Open` for it. Lists record only those as touched, so a
/// list never makes its own run inaccessible to the person who asked for it.
pub async fn visible_case_titles(
    user: &User,
    firm_id: i64,
    case_ids: Option<&[i64]>,
) -> laravel::Result<std::collections::HashMap<i64, Option<String>>> {
    let rows = laravel::db::table("legal_cases")
        .select(["id", "title", "is_sealed"])
        .filter(LegalCase::disclosure_visibility(user.id, firm_id))
        .filter(case_ids.map(|ids| LegalCase::id.is_in(ids)))
        .get::<CaseTitleRow>()
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.id, (!row.is_sealed).then_some(row.title)))
        .collect())
}

/// The ids of the cases [`resolve_case`] answers `Open` for, as a subquery for lists over many cases.
pub fn open_case_ids(user: &User, firm_id: i64) -> laravel::db::Builder {
    LegalCase::query()
        .filter(LegalCase::disclosure_visibility(user.id, firm_id) & LegalCase::is_sealed.eq(false))
        .select_column(LegalCase::id)
}

/// Resolves a case for a portal-originated operation without a staff `User`.
/// A case in secrecy always returns `CaseAccess::Sealed`; one that is not released returns `CaseAccess::NotFound`
/// (`LegalCase::is_released_to_client`).
pub async fn resolve_case_for_portal(firm_id: i64, case_id: i64) -> laravel::Result<CaseAccess> {
    Box::pin(async move {
        let Some(legal_case) = LegalCase::query()
            .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.eq(case_id))
            .first()
            .await?
        else {
            return Ok(CaseAccess::NotFound);
        };

        if !legal_case.can_be_released_to_client() {
            return Ok(CaseAccess::Sealed { id: legal_case.id });
        }

        if !legal_case.portal_enabled {
            return Ok(CaseAccess::NotFound);
        }

        Ok(open_case(legal_case))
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

/// Loads ONLY the cases that WhatsApp may tell `contact_id` about (`LegalCase::told_on_whatsapp`: released and `normal`)
/// and their curated portal-visible items (#61, ADR 0060). For the WhatsApp assistant; the portal has its own reads.
pub async fn load_cases_told_on_whatsapp(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<PortalVisibleCase>> {
    Box::pin(async move {
        let access = PortalAccess::find_for_contact(firm_id, contact_id).await?;
        if !access.is_some_and(|a| a.is_login_allowed()) {
            return Ok(Vec::new());
        }

        let cases = cases_told_on_whatsapp(firm_id, contact_id).await?;
        let mut out = Vec::with_capacity(cases.len());
        for legal_case in cases {
            // Defense in depth: never read the text of a case that may not leave.
            if !legal_case.may_be_told_on_whatsapp() {
                continue;
            }
            out.push(portal_visible_case(firm_id, contact_id, legal_case).await?);
        }
        Ok(out)
    })
    .await
}

/// Which released cases of a contact WhatsApp may speak about at this moment.
#[derive(Default)]
pub struct WhatsappScope {
    pub told: Vec<i64>,
    /// The client can open a case in the portal that is not told on WhatsApp. Never which, nor how many.
    pub keeps_cases_apart: bool,
}

/// Empty without access to the portal: a hint at the portal would give away that a case exists.
pub async fn whatsapp_scope(firm_id: i64, contact_id: i64) -> laravel::Result<WhatsappScope> {
    let access = PortalAccess::find_for_contact(firm_id, contact_id).await?;
    if !access.is_some_and(|access| access.is_login_allowed()) {
        return Ok(WhatsappScope::default());
    }
    let released = LegalCase::query()
        .filter(LegalCase::released_to_client(firm_id, contact_id))
        .get()
        .await?;
    let (told, apart): (Vec<_>, Vec<_>) = released.into_iter().partition(LegalCase::may_be_told_on_whatsapp);
    Ok(WhatsappScope {
        told: told.into_iter().map(|legal_case| legal_case.id).collect(),
        keeps_cases_apart: !apart.is_empty(),
    })
}

async fn cases_told_on_whatsapp(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<LegalCase>> {
    LegalCase::query()
        .filter(LegalCase::told_on_whatsapp(firm_id, contact_id))
        .order_by(LegalCase::updated_at.desc())
        .order_by(LegalCase::id.desc())
        .limit(20)
        .get()
        .await
}

async fn portal_visible_case(
    firm_id: i64,
    contact_id: i64,
    legal_case: LegalCase,
) -> laravel::Result<PortalVisibleCase> {
    let text = legal_case.text();
    let movements = portal_movements(firm_id, legal_case.id).await?;
    let deadlines = portal_deadlines(firm_id, legal_case.id).await?;
    let open_document_requests = portal_document_requests(firm_id, contact_id, legal_case.id).await?;
    Ok(PortalVisibleCase {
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
    })
}

async fn portal_movements(firm_id: i64, case_id: i64) -> laravel::Result<Vec<PortalVisibleMovement>> {
    let publications = Publication::query()
        .filter(
            Publication::firm_id.eq(firm_id)
                & Publication::legal_case_id.eq(Some(case_id))
                & Publication::portal_visible.eq(true)
                & Publication::portal_summary_approved_at.is_not_null()
                & Publication::portal_summary_encrypted.is_not_null(),
        )
        .order_by(Publication::availability_date.desc())
        .order_by(Publication::id.desc())
        .limit(10)
        .get()
        .await?;
    Ok(publications
        .into_iter()
        .filter_map(|p| {
            let summary = p.portal_summary_encrypted.as_ref()?.as_str().to_string();
            Some(PortalVisibleMovement {
                id: p.id,
                availability_date: p.availability_date.to_string(),
                summary,
            })
        })
        .collect())
}

async fn portal_deadlines(firm_id: i64, case_id: i64) -> laravel::Result<Vec<PortalVisibleDeadline>> {
    let deadlines = Deadline::query()
        .filter(
            Deadline::firm_id.eq(firm_id)
                & Deadline::legal_case_id.eq(case_id)
                & Deadline::portal_visible.eq(true)
                & Deadline::cancelled_at.is_null(),
        )
        .order_by(Deadline::fatal_deadline.asc())
        .order_by(Deadline::id.asc())
        .limit(10)
        .get()
        .await?;
    Ok(deadlines
        .into_iter()
        .map(|d| PortalVisibleDeadline {
            id: d.id,
            title: d.title,
            kind: d.kind,
            soft_deadline: Some(d.soft_deadline.to_string()),
            fatal_deadline: d.fatal_deadline.to_string(),
            completed: d.completed_at.is_some(),
        })
        .collect())
}

async fn portal_document_requests(
    firm_id: i64,
    contact_id: i64,
    case_id: i64,
) -> laravel::Result<Vec<PortalVisibleDocumentRequest>> {
    let requirements = DocumentRequirement::query()
        .filter(
            DocumentRequirement::firm_id.eq(firm_id)
                & DocumentRequirement::legal_case_id.eq(case_id)
                & DocumentRequirement::contact_id.eq(contact_id)
                & DocumentRequirement::portal_requested.eq(true)
                & DocumentRequirement::status.is_in(vec!["pendente", "requer_atencao", "recusado"]),
        )
        .order_by(DocumentRequirement::id.desc())
        .limit(10)
        .get()
        .await?;
    Ok(requirements
        .into_iter()
        .map(|r| PortalVisibleDocumentRequest {
            id: r.id,
            label: r.label_encrypted.as_str().to_string(),
            expected_kind_label: expected_kind_label_pt(&r.expected_kind).to_string(),
            instruction: r.portal_instruction_encrypted.as_ref().map(|i| i.as_str().to_string()),
            due_on: r.portal_due_on.map(|d| d.to_string()),
            status: r.status,
        })
        .collect())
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

    Ok(cases.iter().map(CasePickerItem::new).collect())
}

use crate::models::case_act_explanation::{CaseActExplanation, STATUS_APPROVED, STATUS_SENT, act_kind_label_pt};
use crate::models::confidentiality::LEVEL_NORMAL;
use crate::models::{Deadline, DocumentRequirement, LegalCase, Publication, expected_kind_label_pt};
use crate::services::portal::{self, AuthenticatedPortalClient};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use super::{
    PortalCaseActExplanationView, PortalCaseSummary, PortalClient, PortalDeadlineView, PortalDocumentRequestView,
    PortalFirmView, PortalMovementView, case_status_label_pt, deadline_kind_label_pt, request_ip, request_ua,
    requirement_portal_status_pt,
};

const OPEN_REQUEST_STATUSES: [&str; 3] = ["pendente", "requer_atencao", "recusado"];

fn case_summary(c: LegalCase, open_requests_count: i64) -> PortalCaseSummary {
    PortalCaseSummary {
        id: c.id,
        title: c.title,
        case_number: c.case_number,
        status_label: case_status_label_pt(&c.status),
        status: c.status,
        court: c.court,
        portal_status_summary: c
            .portal_status_summary_encrypted
            .as_ref()
            .map(|s| s.as_str().to_string()),
        open_requests_count,
    }
}

fn portal_page(component: &'static str, props: impl inertia::IntoProps) -> Page {
    inertia::render(component, props)
        .without_ssr()
        .encrypt_history(true)
        .with_header("cache-control", "private, no-store")
}

/// Open document requests per case, for the cases listed on the portal home.
async fn open_request_counts(
    client: &AuthenticatedPortalClient,
    case_ids: Vec<i64>,
) -> laravel::Result<std::collections::HashMap<i64, i64>> {
    let mut open_counts = std::collections::HashMap::<i64, i64>::new();
    if case_ids.is_empty() {
        return Ok(open_counts);
    }
    let reqs = DocumentRequirement::query()
        .filter(
            DocumentRequirement::firm_id.eq(client.firm.id)
                & DocumentRequirement::contact_id.eq(client.contact.id)
                & DocumentRequirement::legal_case_id.is_in(case_ids)
                & DocumentRequirement::portal_requested.eq(true)
                & DocumentRequirement::status.is_in(OPEN_REQUEST_STATUSES.to_vec()),
        )
        .get()
        .await?;
    for r in reqs {
        *open_counts.entry(r.legal_case_id).or_default() += 1;
    }
    Ok(open_counts)
}

pub async fn index(PortalClient(client): PortalClient) -> laravel::Result<Page> {
    let cases = LegalCase::query()
        .filter(
            LegalCase::firm_id.eq(client.firm.id)
                & LegalCase::contact_id.eq(Some(client.contact.id))
                & LegalCase::portal_enabled.eq(true)
                & LegalCase::is_sealed.eq(false)
                & LegalCase::strict_seal.eq(false)
                & LegalCase::confidentiality_level.eq(LEVEL_NORMAL),
        )
        .order_by(LegalCase::updated_at.desc())
        .order_by(LegalCase::id.desc())
        .get()
        .await?;

    let open_counts = open_request_counts(&client, cases.iter().map(|c| c.id).collect()).await?;
    let case_views: Vec<PortalCaseSummary> = cases
        .into_iter()
        .map(|c| {
            let count = open_counts.get(&c.id).copied().unwrap_or(0);
            case_summary(c, count)
        })
        .collect();

    Ok(portal_page(
        "Portal/Index",
        props! {
            firm => PortalFirmView::from(&client.firm),
            contact_name => client.contact.name.clone(),
            cases => case_views,
        },
    ))
}

async fn portal_movements(
    client: &AuthenticatedPortalClient,
    case_id: i64,
) -> laravel::Result<Vec<PortalMovementView>> {
    let publications = Publication::query()
        .filter(
            Publication::firm_id.eq(client.firm.id)
                & Publication::legal_case_id.eq(Some(case_id))
                & Publication::portal_visible.eq(true)
                & Publication::portal_summary_approved_at.is_not_null()
                & Publication::portal_summary_encrypted.is_not_null(),
        )
        .order_by(Publication::availability_date.desc())
        .order_by(Publication::id.desc())
        .limit(50)
        .get()
        .await?;
    Ok(publications
        .into_iter()
        .filter_map(|p| {
            let summary = p.portal_summary_encrypted.as_ref()?.as_str().to_string();
            Some(PortalMovementView {
                id: p.id,
                availability_date: p.availability_date,
                summary,
            })
        })
        .collect())
}

fn deadline_view(d: Deadline) -> PortalDeadlineView {
    let status_label = if d.completed_at.is_some() {
        "Concluído"
    } else {
        "Em aberto"
    };
    PortalDeadlineView {
        id: d.id,
        title: d.title,
        kind_label: deadline_kind_label_pt(&d.kind),
        kind: d.kind,
        soft_deadline: d.soft_deadline,
        fatal_deadline: d.fatal_deadline,
        status_label,
    }
}

async fn portal_deadlines(
    client: &AuthenticatedPortalClient,
    case_id: i64,
) -> laravel::Result<Vec<PortalDeadlineView>> {
    let deadlines = Deadline::query()
        .filter(
            Deadline::firm_id.eq(client.firm.id)
                & Deadline::legal_case_id.eq(case_id)
                & Deadline::portal_visible.eq(true)
                & Deadline::cancelled_at.is_null(),
        )
        .order_by(Deadline::fatal_deadline.asc())
        .order_by(Deadline::id.asc())
        .limit(50)
        .get()
        .await?;
    Ok(deadlines.into_iter().map(deadline_view).collect())
}

fn document_request_view(r: DocumentRequirement) -> PortalDocumentRequestView {
    let can_upload = matches!(r.status.as_str(), "pendente" | "requer_atencao" | "recusado");
    let client_message = if matches!(r.status.as_str(), "requer_atencao" | "recusado") {
        r.portal_client_message_encrypted
            .as_ref()
            .map(|m| m.as_str().to_string())
    } else {
        None
    };
    PortalDocumentRequestView {
        id: r.id,
        label: r.label_encrypted.as_str().to_string(),
        expected_kind_label: expected_kind_label_pt(&r.expected_kind),
        instruction: r.portal_instruction_encrypted.as_ref().map(|i| i.as_str().to_string()),
        due_on: r.portal_due_on,
        status_label: requirement_portal_status_pt(&r.status),
        client_message,
        can_upload,
    }
}

async fn portal_requests(
    client: &AuthenticatedPortalClient,
    case_id: i64,
) -> laravel::Result<Vec<PortalDocumentRequestView>> {
    let requirements = DocumentRequirement::query()
        .filter(
            DocumentRequirement::firm_id.eq(client.firm.id)
                & DocumentRequirement::legal_case_id.eq(case_id)
                & DocumentRequirement::contact_id.eq(client.contact.id)
                & DocumentRequirement::portal_requested.eq(true),
        )
        .order_by(DocumentRequirement::id.desc())
        .get()
        .await?;
    Ok(requirements.into_iter().map(document_request_view).collect())
}

async fn find_portal_case(client: &AuthenticatedPortalClient, case_id: i64) -> laravel::Result<LegalCase> {
    LegalCase::query()
        .filter(
            LegalCase::firm_id.eq(client.firm.id)
                & LegalCase::id.eq(case_id)
                & LegalCase::contact_id.eq(Some(client.contact.id))
                & LegalCase::portal_enabled.eq(true)
                & LegalCase::is_sealed.eq(false)
                & LegalCase::strict_seal.eq(false)
                & LegalCase::confidentiality_level.eq(LEVEL_NORMAL),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn portal_explanations(
    client: &AuthenticatedPortalClient,
    case_id: i64,
) -> laravel::Result<Vec<PortalCaseActExplanationView>> {
    let rows = CaseActExplanation::query()
        .filter(
            CaseActExplanation::firm_id.eq(client.firm.id)
                & CaseActExplanation::legal_case_id.eq(case_id)
                & CaseActExplanation::portal_visible.eq(true)
                & CaseActExplanation::status.is_in(vec![STATUS_APPROVED.to_string(), STATUS_SENT.to_string()])
                & CaseActExplanation::approved_text_encrypted.is_not_null(),
        )
        .order_by(CaseActExplanation::act_date.desc())
        .order_by(CaseActExplanation::id.desc())
        .limit(50)
        .get()
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|e| {
            let explanation = e.approved_text_encrypted.as_ref()?.as_str().to_string();
            Some(PortalCaseActExplanationView {
                id: e.id,
                source_kind: e.source_kind,
                act_kind_label: act_kind_label_pt(&e.act_kind),
                act_kind: e.act_kind,
                act_date: e.act_date,
                explanation,
                approved_at: e.approved_at.map(|ts| ts.to_string()),
            })
        })
        .collect())
}

pub async fn show_case(
    PortalClient(client): PortalClient,
    Params(case_id): Params<i64>,
    request: Request,
) -> laravel::Result<Page> {
    let legal_case = find_portal_case(&client, case_id).await?;

    let movements = portal_movements(&client, legal_case.id).await?;
    let act_explanations = portal_explanations(&client, legal_case.id).await?;
    let deadlines = portal_deadlines(&client, legal_case.id).await?;
    let requests = portal_requests(&client, legal_case.id).await?;
    record_case_view_audit(&client, legal_case.id, &request).await?;

    let open_requests = requests.iter().filter(|r| r.can_upload).count() as i64;
    let case_view = case_summary(legal_case, open_requests);

    Ok(portal_page(
        "Portal/CaseShow",
        props! {
            firm => PortalFirmView::from(&client.firm),
            contact_name => client.contact.name.clone(),
            legal_case => case_view,
            movements => movements,
            act_explanations => act_explanations,
            deadlines => deadlines,
            document_requests => requests,
        },
    ))
}

async fn record_case_view_audit(
    client: &AuthenticatedPortalClient,
    case_id: i64,
    request: &Request,
) -> laravel::Result<()> {
    let ip = request_ip(request);
    let ua = request_ua(request);
    portal::record_audit(
        client.firm.id,
        Some(client.contact.id),
        Some(case_id),
        None,
        "portal.case.viewed",
        ip.as_deref(),
        ua.as_deref(),
        json!({}),
    )
    .await
}

use crate::models::{Deadline, DocumentRequirement, LegalCase, Publication, expected_kind_label_pt};
use crate::services::portal::{self};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use super::{
    PortalCaseSummary, PortalClient, PortalDeadlineView, PortalDocumentRequestView, PortalFirmView, PortalMovementView,
    case_status_label_pt, deadline_kind_label_pt, request_ip, request_ua, requirement_portal_status_pt,
};

pub async fn index(PortalClient(client): PortalClient) -> laravel::Result<Page> {
    let cases = LegalCase::query()
        .filter(
            LegalCase::firm_id.eq(client.firm.id)
                & LegalCase::contact_id.eq(Some(client.contact.id))
                & LegalCase::portal_enabled.eq(true)
                & LegalCase::is_sealed.eq(false),
        )
        .order_by(LegalCase::updated_at.desc())
        .order_by(LegalCase::id.desc())
        .get()
        .await?;

    let case_ids: Vec<i64> = cases.iter().map(|c| c.id).collect();
    let mut open_counts = std::collections::HashMap::<i64, i64>::new();
    if !case_ids.is_empty() {
        let reqs = DocumentRequirement::query()
            .filter(
                DocumentRequirement::firm_id.eq(client.firm.id)
                    & DocumentRequirement::contact_id.eq(client.contact.id)
                    & DocumentRequirement::legal_case_id.is_in(case_ids)
                    & DocumentRequirement::portal_requested.eq(true)
                    & DocumentRequirement::status.is_in(vec!["pendente", "requer_atencao", "recusado"]),
            )
            .get()
            .await?;
        for r in reqs {
            *open_counts.entry(r.legal_case_id).or_default() += 1;
        }
    }

    let case_views: Vec<PortalCaseSummary> = cases
        .into_iter()
        .map(|c| {
            let count = open_counts.get(&c.id).copied().unwrap_or(0);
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
                open_requests_count: count,
            }
        })
        .collect();

    Ok(inertia::render(
        "Portal/Index",
        props! {
            firm => PortalFirmView::from(&client.firm),
            contact_name => client.contact.name.clone(),
            cases => case_views,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn show_case(
    PortalClient(client): PortalClient,
    Params(case_id): Params<i64>,
    request: Request,
) -> laravel::Result<Page> {
    let legal_case = LegalCase::query()
        .filter(
            LegalCase::firm_id.eq(client.firm.id)
                & LegalCase::id.eq(case_id)
                & LegalCase::contact_id.eq(Some(client.contact.id))
                & LegalCase::portal_enabled.eq(true)
                & LegalCase::is_sealed.eq(false),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    let movements = Publication::query()
        .filter(
            Publication::firm_id.eq(client.firm.id)
                & Publication::legal_case_id.eq(Some(legal_case.id))
                & Publication::portal_visible.eq(true)
                & Publication::portal_summary_approved_at.is_not_null()
                & Publication::portal_summary_encrypted.is_not_null(),
        )
        .order_by(Publication::availability_date.desc())
        .order_by(Publication::id.desc())
        .limit(50)
        .get()
        .await?
        .into_iter()
        .filter_map(|p| {
            let summary = p.portal_summary_encrypted.as_ref()?.as_str().to_string();
            Some(PortalMovementView {
                id: p.id,
                availability_date: p.availability_date,
                summary,
            })
        })
        .collect::<Vec<_>>();

    let deadlines = Deadline::query()
        .filter(
            Deadline::firm_id.eq(client.firm.id)
                & Deadline::legal_case_id.eq(legal_case.id)
                & Deadline::portal_visible.eq(true)
                & Deadline::cancelled_at.is_null(),
        )
        .order_by(Deadline::fatal_deadline.asc())
        .order_by(Deadline::id.asc())
        .limit(50)
        .get()
        .await?
        .into_iter()
        .map(|d| {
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
        })
        .collect::<Vec<_>>();

    let requests = DocumentRequirement::query()
        .filter(
            DocumentRequirement::firm_id.eq(client.firm.id)
                & DocumentRequirement::legal_case_id.eq(legal_case.id)
                & DocumentRequirement::contact_id.eq(client.contact.id)
                & DocumentRequirement::portal_requested.eq(true),
        )
        .order_by(DocumentRequirement::id.desc())
        .get()
        .await?
        .into_iter()
        .map(|r| {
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
        })
        .collect::<Vec<_>>();

    let ip = request_ip(&request);
    let ua = request_ua(&request);
    portal::record_audit(
        client.firm.id,
        Some(client.contact.id),
        Some(legal_case.id),
        None,
        "portal.case.viewed",
        ip.as_deref(),
        ua.as_deref(),
        json!({}),
    )
    .await?;

    let case_view = PortalCaseSummary {
        id: legal_case.id,
        title: legal_case.title,
        case_number: legal_case.case_number,
        status_label: case_status_label_pt(&legal_case.status),
        status: legal_case.status,
        court: legal_case.court,
        portal_status_summary: legal_case
            .portal_status_summary_encrypted
            .as_ref()
            .map(|s| s.as_str().to_string()),
        open_requests_count: requests.iter().filter(|r| r.can_upload).count() as i64,
    };

    Ok(inertia::render(
        "Portal/CaseShow",
        props! {
            firm => PortalFirmView::from(&client.firm),
            contact_name => client.contact.name.clone(),
            legal_case => case_view,
            movements => movements,
            deadlines => deadlines,
            document_requests => requests,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

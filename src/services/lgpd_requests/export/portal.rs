//! What the portal holds about the person: the access, the log, and what is released to them (#62, ADR 0058).

use laravel::db;

use crate::services::portal;

use super::types::{
    ExportedPortal, ExportedPortalAccess, ExportedPortalAudit, ExportedPortalDocument, ExportedPortalInvoice,
};

pub(super) async fn load_portal(firm_id: i64, contact_id: i64) -> laravel::Result<ExportedPortal> {
    let access = db::query!(
        "SELECT status,
                EXTRACT(EPOCH FROM invited_at)::bigint AS invited_at,
                EXTRACT(EPOCH FROM activated_at)::bigint AS activated_at,
                EXTRACT(EPOCH FROM revoked_at)::bigint AS revoked_at,
                EXTRACT(EPOCH FROM last_login_at)::bigint AS last_login_at,
                legal_basis
         FROM portal_accesses
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .select_one_as::<ExportedPortalAccess>()
    .await?;

    let audit_logs = db::query!(
        "SELECT action, legal_case_id,
                EXTRACT(EPOCH FROM created_at)::bigint AS created_at
         FROM portal_audit_logs
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}
         ORDER BY created_at ASC, id ASC"
    )
    .select_as::<ExportedPortalAudit>()
    .await?;

    Ok(ExportedPortal {
        access,
        audit_logs,
        documents: load_documents(firm_id, contact_id).await?,
        invoices: load_invoices(firm_id, contact_id).await?,
    })
}

async fn load_documents(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedPortalDocument>> {
    let documents = portal::released_documents(firm_id, contact_id, None, None).await?;
    Ok(documents
        .into_iter()
        .map(|document| ExportedPortalDocument {
            released_at: document.released_at.as_second(),
            legal_case_id: document.legal_case_id,
            name: document.name.into_inner(),
        })
        .collect())
}

async fn load_invoices(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedPortalInvoice>> {
    let invoices = portal::invoices_for_client(firm_id, contact_id).await?;
    Ok(invoices
        .into_iter()
        .map(|invoice| ExportedPortalInvoice {
            number: invoice.number,
            issued_on: invoice.issued_on,
            due_on: invoice.due_on,
            net_cents: invoice.net_cents,
            state: invoice.state,
        })
        .collect())
}

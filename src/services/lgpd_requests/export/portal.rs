//! What the portal holds about the person: the access, the log, and what is released to them (#62, ADR 0058).

use laravel::db;

use crate::services::portal;
use crate::support::lenient_encrypted::{LenientEncrypted, exported};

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

/// What is stored, also of a case whose portal is off at the moment.
async fn load_documents(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedPortalDocument>> {
    let releases = db::query!(
        "SELECT id, name_encrypted, legal_case_id, EXTRACT(EPOCH FROM released_at)::bigint
         FROM portal_document_releases
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}
         ORDER BY released_at DESC, id DESC"
    )
    .select_as::<(i64, LenientEncrypted<String>, i64, i64)>()
    .await?;
    Ok(releases
        .into_iter()
        .map(|(id, name, legal_case_id, released_at)| ExportedPortalDocument {
            name: exported(&name, "portal_document_releases", id),
            legal_case_id,
            released_at,
        })
        .collect())
}

async fn load_invoices(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedPortalInvoice>> {
    let invoices = portal::stored_invoices(firm_id, contact_id).await?;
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

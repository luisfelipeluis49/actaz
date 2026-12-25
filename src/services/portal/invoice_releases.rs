//! Issued invoices that staff show to their client in the portal (#519, ADR 0058, ADR 0099).
//!
//! A row in `portal_invoice_releases` means "shown". The client is always the one on the invoice. An invoice that bills
//! a case in secrecy is never shown, and sealing a case ends the release of every invoice that bills it.

use crate::models::record_activity;
use crate::services::crm_funnel::hold_firm;
use crate::services::invoicing::{self, InvoiceFilter};
use crate::support::validation::field_error;
use laravel::db::{self, Transaction};
use laravel::time::Timestamp;
use serde_json::json;
use std::collections::HashMap;

use super::document_releases::EndOf;
use super::{access, record_audit, withdraw_empty_notices};

/// An invoice the client may open now.
#[derive(db::FromRow)]
pub struct ReleasedInvoice {
    pub id: i64,
    pub public_id: String,
    pub invoice_id: i64,
    pub announced_by_mail_id: Option<i64>,
}

/// Every invoice this contact may open now, or only the one behind `public_id`.
pub async fn released_invoices(
    firm_id: i64,
    contact_id: i64,
    public_id: Option<&str>,
) -> laravel::Result<Vec<ReleasedInvoice>> {
    db::query!(
        "SELECT r.id, r.public_id, r.invoice_id, r.announced_by_mail_id
         FROM portal_invoice_releases r
         JOIN invoices i ON i.firm_id = r.firm_id AND i.id = r.invoice_id
         WHERE r.firm_id = {firm_id} AND i.client_contact_id = {contact_id} AND i.status IN ('emitida', 'cancelada')
           AND ({public_id}::text IS NULL OR r.public_id = {public_id})
           AND NOT EXISTS (
               SELECT 1 FROM invoice_items ii
               LEFT JOIN time_entries te ON te.firm_id = ii.firm_id AND te.id = ii.time_entry_id
               JOIN legal_cases c ON c.firm_id = ii.firm_id
                    AND c.id = COALESCE(ii.legal_case_id_snapshot, te.legal_case_id)
               WHERE ii.firm_id = i.firm_id AND ii.invoice_id = i.id
                 AND (c.is_sealed OR c.strict_seal OR c.confidentiality_level = 'sigiloso')
           )
         ORDER BY r.id"
    )
    .select_as::<ReleasedInvoice>()
    .await
}

/// The invoice behind an address of the portal, or `404`.
pub async fn find_released_invoice(firm_id: i64, contact_id: i64, public_id: &str) -> laravel::Result<ReleasedInvoice> {
    if !super::is_public_id(public_id) {
        return Err(laravel::abort(404));
    }
    released_invoices(firm_id, contact_id, Some(public_id))
        .await?
        .pop()
        .ok_or_else(|| laravel::abort(404))
}

/// One line of the client's list.
#[derive(serde::Serialize)]
pub struct ClientInvoiceRow {
    pub public_id: String,
    pub number: Option<String>,
    pub issued_on: Option<String>,
    pub due_on: Option<String>,
    pub net_cents: String,
    /// `aberta`, `vencida`, `paga` or `cancelada`.
    pub state: &'static str,
    /// What is still owed, when a part is paid already.
    pub open_cents: Option<String>,
}

/// The client's invoices, newest first, with the state the firm sees too.
pub async fn invoices_for_client(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ClientInvoiceRow>> {
    let released = released_invoices(firm_id, contact_id, None).await?;
    let public_ids = released.into_iter().map(|r| (r.invoice_id, r.public_id)).collect();
    client_rows(firm_id, contact_id, public_ids).await
}

/// Every release that is stored for this contact, whether they can open it now or not, for the copy of their data.
pub async fn stored_invoices(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ClientInvoiceRow>> {
    let stored = db::query!(
        "SELECT r.invoice_id, r.public_id FROM portal_invoice_releases r
         JOIN invoices i ON i.firm_id = r.firm_id AND i.id = r.invoice_id
         WHERE r.firm_id = {firm_id} AND i.client_contact_id = {contact_id}"
    )
    .select_as::<(i64, String)>()
    .await?;
    client_rows(firm_id, contact_id, stored.into_iter().collect()).await
}

/// The invoices behind these addresses, by the id of the invoice.
async fn client_rows(
    firm_id: i64,
    contact_id: i64,
    mut public_ids: HashMap<i64, String>,
) -> laravel::Result<Vec<ClientInvoiceRow>> {
    if public_ids.is_empty() {
        return Ok(Vec::new());
    }
    let filter = InvoiceFilter {
        client_id: Some(contact_id),
        ..InvoiceFilter::default()
    };
    let listed = invoicing::filtered_invoices(firm_id, &filter).await?;
    Ok(listed
        .into_iter()
        .filter_map(|row| {
            let public_id = public_ids.remove(&row.invoice.id)?;
            Some(ClientInvoiceRow {
                public_id,
                state: client_state(&row.invoice.status, row.payment_state.as_deref()),
                open_cents: still_open(&row),
                number: row.invoice.invoice_number,
                issued_on: row.invoice.issued_on,
                due_on: row.invoice.due_on,
                net_cents: row.invoice.net_cents,
            })
        })
        .collect())
}

/// The amount left of an issued invoice that is paid in part, as the firm's list says it.
fn still_open(row: &invoicing::ListedInvoice) -> Option<String> {
    let owes = matches!(row.payment_state.as_deref(), Some("parcial" | "vencida"));
    (owes && row.outstanding_cents != row.invoice.net_cents).then(|| row.outstanding_cents.clone())
}

/// An invoice that is paid in part is still open for the client.
fn client_state(status: &str, payment: Option<&str>) -> &'static str {
    match (status, payment) {
        ("cancelada", _) => "cancelada",
        (_, Some("paga")) => "paga",
        (_, Some("vencida")) => "vencida",
        _ => "aberta",
    }
}

/// Notes that the client opened an invoice, or saved its PDF. The release is checked again, since drawing the page takes
/// a while: `404` when it ended in between.
pub async fn record_invoice_view(
    firm_id: i64,
    contact_id: i64,
    public_id: &str,
    action: &str,
    (ip, user_agent): (Option<&str>, Option<&str>),
) -> laravel::Result<()> {
    access::ensure_live(firm_id, contact_id).await?;
    let released = find_released_invoice(firm_id, contact_id, public_id).await?;
    let metadata = json!({ "invoice_id": released.invoice_id });
    record_audit(firm_id, Some(contact_id), None, None, action, ip, user_agent, metadata).await
}

/// Since when the client sees the invoice, for the page of the firm.
pub async fn invoice_shown_since(firm_id: i64, invoice_id: i64) -> laravel::Result<Option<Timestamp>> {
    db::query!(
        "SELECT released_at FROM portal_invoice_releases WHERE firm_id = {firm_id} AND invoice_id = {invoice_id}"
    )
    .scalar::<Timestamp>()
    .await
}

/// Shows an issued invoice to its client, and returns that client.
pub async fn show_invoice(firm_id: i64, invoice_id: i64, actor_user_id: i64) -> laravel::Result<i64> {
    db::transaction(async |tx| {
        hold_firm(tx, firm_id).await?;
        lock_cases_of_invoice(tx, firm_id, invoice_id).await?;
        show_invoice_in(tx, (firm_id, invoice_id), actor_user_id, SECRET_CASE).await
    })
    .await
}

/// Holds the cases an invoice bills, so none can be sealed in the meantime. Whoever saves a case locks the firm, then the
/// case, then the lines of its invoices. So the transaction takes the firm before this (as strongly as it will need it:
/// an issue takes it alone, with `invoicing::lock_firm`), and everything else after it.
pub async fn lock_cases_of_invoice(tx: &mut Transaction<'_>, firm_id: i64, invoice_id: i64) -> laravel::Result<()> {
    tx.query(
        "SELECT c.id FROM legal_cases c WHERE c.firm_id = $1 AND c.id IN (
             SELECT COALESCE(ii.legal_case_id_snapshot, te.legal_case_id) FROM invoice_items ii
             LEFT JOIN time_entries te ON te.firm_id = ii.firm_id AND te.id = ii.time_entry_id
             WHERE ii.firm_id = $1 AND ii.invoice_id = $2)
         ORDER BY c.id FOR UPDATE",
    )
    .bind(firm_id)
    .bind(invoice_id)
    .select_as::<(i64,)>()
    .await?;
    Ok(())
}

/// Why an invoice is refused.
const SECRET_CASE: &str = "Esta fatura cobra um processo em segredo de justiça e não pode ir para o portal.";
/// The same at the issue, which can still go on without the portal.
pub const SECRET_CASE_AT_ISSUE: &str = "Esta fatura cobra um processo em segredo de justiça e não pode ir para o \
     portal. Ela pode ser emitida com a opção de mostrar no portal desmarcada.";

/// [`show_invoice`] inside a transaction that holds the cases ([`lock_cases_of_invoice`]). `secret_case` is what staff
/// read when one of them is in secrecy.
pub async fn show_invoice_in(
    tx: &mut Transaction<'_>,
    (firm_id, invoice_id): (i64, i64),
    actor_user_id: i64,
    secret_case: &str,
) -> laravel::Result<i64> {
    let contact_id = lock_issued_invoice(tx, firm_id, invoice_id).await?;
    let public_id = super::new_public_id();
    let now = laravel::now().timestamp();
    let inserted = tx
        .query(
            "INSERT INTO portal_invoice_releases (firm_id, public_id, invoice_id, released_by_id, released_at)
             VALUES ($1, $2, $3, $4, $5) ON CONFLICT (firm_id, invoice_id) DO NOTHING RETURNING id",
        )
        .bind(firm_id)
        .bind(&public_id)
        .bind(invoice_id)
        .bind(actor_user_id)
        .bind(now)
        .scalar::<i64>()
        .await?;
    if inserted.is_none() {
        return Ok(contact_id);
    }
    if released_invoices(firm_id, contact_id, Some(&public_id))
        .await?
        .is_empty()
    {
        return Err(field_error("show_in_portal", secret_case));
    }
    audit_staff_act((firm_id, invoice_id), contact_id, actor_user_id, "shown").await?;
    Ok(contact_id)
}

/// The client of an issued invoice, which cannot be cancelled while it is being shown.
async fn lock_issued_invoice(tx: &mut Transaction<'_>, firm_id: i64, invoice_id: i64) -> laravel::Result<i64> {
    let (contact_id, status) = tx
        .query("SELECT client_contact_id, status FROM invoices WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(invoice_id)
        .select_one_as::<(i64, String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if status != "emitida" {
        return Err(field_error(
            "show_in_portal",
            "Só uma fatura emitida pode ir para o portal.",
        ));
    }
    Ok(contact_id)
}

/// Takes an invoice out of the portal.
pub async fn hide_invoice(firm_id: i64, invoice_id: i64, actor_user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let contact_id = tx
            .query("SELECT client_contact_id FROM invoices WHERE firm_id = $1 AND id = $2")
            .bind(firm_id)
            .bind(invoice_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let hidden = tx
            .query("DELETE FROM portal_invoice_releases WHERE firm_id = $1 AND invoice_id = $2")
            .bind(firm_id)
            .bind(invoice_id)
            .delete()
            .await?;
        if hidden == 0 {
            return Ok(());
        }
        audit_staff_act((firm_id, invoice_id), contact_id, actor_user_id, "hidden").await?;
        withdraw_empty_notices(firm_id, contact_id).await
    })
    .await
}

/// In the log of the portal and in the history of the invoice.
async fn audit_staff_act(
    (firm_id, invoice_id): (i64, i64),
    contact_id: i64,
    actor_user_id: i64,
    act: &str,
) -> laravel::Result<()> {
    record_audit(
        firm_id,
        Some(contact_id),
        None,
        Some(actor_user_id),
        &format!("portal.invoice.{act}"),
        None,
        None,
        json!({ "invoice_id": invoice_id }),
    )
    .await?;
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        &format!("finance.invoice.portal_{act}"),
        Some("Invoice"),
        Some(invoice_id),
        json!({}),
    )
    .await?;
    Ok(())
}

/// Ends the releases of every invoice that bills a case, or of every invoice of a client.
pub(super) async fn end_invoice_releases(firm_id: i64, end: EndOf) -> laravel::Result<()> {
    let (case_id, contact_id) = match end {
        EndOf::Case(id) => (Some(id), None),
        EndOf::Contact(id) => (None, Some(id)),
    };
    db::query!(
        "WITH ended AS (
             DELETE FROM portal_invoice_releases r USING invoices i
             WHERE r.firm_id = {firm_id} AND i.firm_id = r.firm_id AND i.id = r.invoice_id
               AND (i.client_contact_id = {contact_id}::bigint OR EXISTS (
                   SELECT 1 FROM invoice_items ii
                   LEFT JOIN time_entries te ON te.firm_id = ii.firm_id AND te.id = ii.time_entry_id
                   WHERE ii.firm_id = i.firm_id AND ii.invoice_id = i.id
                     AND COALESCE(ii.legal_case_id_snapshot, te.legal_case_id) = {case_id}::bigint))
             RETURNING r.firm_id, i.client_contact_id, r.invoice_id
         )
         INSERT INTO portal_audit_logs (firm_id, contact_id, action, metadata)
         SELECT firm_id, client_contact_id, 'portal.invoice.release_ended',
                jsonb_build_object('invoice_id', invoice_id)
         FROM ended"
    )
    .insert()
    .await?;
    Ok(())
}

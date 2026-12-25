//! The list of invoices: what it is filtered by, how much of each one was paid, and its pages (#519).
use laravel::db;
use serde::Serialize;

use super::{InvoiceRow, invoices_of};

pub const INVOICES_PER_PAGE: usize = 25;

/// Every filter is optional. `status` also takes the payment states of an issued invoice.
#[derive(Debug, Default, Clone, Serialize)]
pub struct InvoiceFilter {
    pub status: Option<String>,
    pub client_id: Option<i64>,
    /// Part of the client's name or of the invoice number; accents and case make no difference.
    pub q: Option<String>,
    /// `yyyy-mm`.
    pub month: Option<String>,
}

pub const INVOICE_STATUSES: [&str; 7] = [
    "rascunho",
    "emitida",
    "aberta",
    "parcial",
    "vencida",
    "paga",
    "cancelada",
];

/// What the receivables of an issued invoice say about its payment.
#[derive(Debug, Clone, db::FromRow)]
struct Payment {
    id: i64,
    state: Option<String>,
    outstanding_cents: i64,
}

#[derive(Debug, Serialize)]
pub struct ListedInvoice {
    #[serde(flatten)]
    pub invoice: InvoiceRow,
    /// `aberta`, `parcial`, `vencida` or `paga`; `None` for a draft, a cancelled invoice and one without a receivable.
    pub payment_state: Option<String>,
    pub outstanding_cents: String,
}

#[derive(Debug, Serialize)]
pub struct InvoicePage {
    pub rows: Vec<ListedInvoice>,
    pub total: usize,
    pub page: usize,
    pub per_page: usize,
}

/// One page of the matching invoices. A page past the end is the last one, as after the only invoice of it was removed.
pub async fn invoice_page(firm_id: i64, filter: &InvoiceFilter, page: usize) -> laravel::Result<InvoicePage> {
    let payments = matching(firm_id, filter).await?;
    let last = payments.len().div_ceil(INVOICES_PER_PAGE).max(1);
    let page = page.clamp(1, last);
    let shown = payments.chunks(INVOICES_PER_PAGE).nth(page - 1).unwrap_or_default();
    Ok(InvoicePage {
        rows: listed(firm_id, shown).await?,
        total: payments.len(),
        page,
        per_page: INVOICES_PER_PAGE,
    })
}

/// Every matching invoice, for the export.
pub async fn filtered_invoices(firm_id: i64, filter: &InvoiceFilter) -> laravel::Result<Vec<ListedInvoice>> {
    let payments = matching(firm_id, filter).await?;
    listed(firm_id, &payments).await
}

async fn listed(firm_id: i64, payments: &[Payment]) -> laravel::Result<Vec<ListedInvoice>> {
    let ids = payments.iter().map(|payment| payment.id).collect();
    let rows = invoices_of(firm_id, Some(ids)).await?;
    let mut by_id: std::collections::HashMap<i64, InvoiceRow> = rows.into_iter().map(|row| (row.id, row)).collect();
    Ok(payments
        .iter()
        .filter_map(|payment| {
            by_id.remove(&payment.id).map(|invoice| ListedInvoice {
                invoice,
                payment_state: payment.state.clone(),
                outstanding_cents: payment.outstanding_cents.to_string(),
            })
        })
        .collect())
}

/// The matching invoices, drafts first and then the newest. The fee and the reimbursement of an invoice are two
/// receivables: it is paid when both are, and overdue when one of them is.
async fn matching(firm_id: i64, filter: &InvoiceFilter) -> laravel::Result<Vec<Payment>> {
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    let InvoiceFilter {
        status,
        client_id,
        q,
        month,
    } = filter;
    db::query!(
        "WITH paid AS (
           SELECT t.id, t.status, t.due_on, t.amount_cents - COALESCE((SELECT sum(s.principal_cents)
               FROM finance_title_settlements s
               WHERE s.firm_id=t.firm_id AND s.title_id=t.id AND s.reversed_by_entry_id IS NULL),0) AS outstanding_cents
           FROM finance_titles t WHERE t.firm_id={firm_id} AND t.kind='receber' AND t.status<>'cancelado'
         ), listed AS (
           SELECT i.id, i.status, i.created_at, CASE WHEN i.status='emitida' THEN p.state END AS state,
             COALESCE(p.outstanding_cents,0)::bigint AS outstanding_cents
           FROM invoices i JOIN contacts c ON c.firm_id=i.firm_id AND c.id=i.client_contact_id
           LEFT JOIN LATERAL (
             SELECT sum(paid.outstanding_cents) AS outstanding_cents,
               CASE WHEN bool_and(paid.status='quitado') THEN 'paga'
                 WHEN bool_or(paid.status<>'quitado' AND paid.due_on<{today}::date) THEN 'vencida'
                 WHEN bool_or(paid.status IN ('parcial','quitado')) THEN 'parcial'
                 WHEN count(*)>0 THEN 'aberta' END AS state
             FROM paid WHERE paid.id IN (i.receivable_title_id, i.expense_receivable_title_id)
           ) p ON true
           WHERE i.firm_id={firm_id}
             AND ({client_id}::bigint IS NULL OR i.client_contact_id={client_id})
             AND ({month}::text IS NULL OR to_char(i.competence_month,'YYYY-MM')={month})
             AND ({q}::text IS NULL OR strpos(funnel_stage_name_key(concat_ws(' ',c.name,i.invoice_number)),
                                              funnel_stage_name_key({q}))>0)
         )
         SELECT id, state, outstanding_cents FROM listed
         WHERE {status}::text IS NULL OR status={status} OR state={status}
         ORDER BY (status='rascunho') DESC, created_at DESC, id DESC"
    )
    .select_as::<Payment>()
    .await
}

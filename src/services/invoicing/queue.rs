use crate::services::case_expenses;
use crate::support::lenient_encrypted::shown;
use laravel::db;

use super::{ExpenseQueueRow, GENERIC_SERVICE, InvoiceItemRow, InvoiceRow, QueueRow, StoredInvoiceItem};

pub async fn queue(firm_id: i64) -> laravel::Result<Vec<QueueRow>> {
    let rows = db::query!(
        "SELECT te.id AS time_entry_id, c.id AS client_id, c.name AS client_name, lc.id AS legal_case_id,
           COALESCE(lc.case_number, lc.title) AS case_label,
           lc.is_sealed, te.worked_on, te.minutes,
           COALESCE((SELECT rb.name FROM rate_bands rb WHERE rb.firm_id=te.firm_id AND rb.code=te.band_code_snapshot),
             te.band_code_snapshot) AS band_code,
           trunc((te.rate_cents_snapshot::numeric * te.minutes + 30) / 60)::bigint::text AS amount_cents
         FROM time_entries te JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id
         JOIN contacts c ON c.firm_id=lc.firm_id AND c.id=lc.contact_id
         WHERE te.firm_id={firm_id} AND te.status='aprovado' AND te.billable AND te.invoice_id IS NULL AND c.contact_type='client'
         ORDER BY c.name,c.id,lc.id,te.worked_on,te.id"
    ).select_as::<QueueRow>().await?;
    Ok(rows)
}

/// [`queue`] and the hours that [`blocked`](super::blocked) shows, summed by case: (case, minutes, cents). Each entry
/// is rounded on its own, as the queue does.
pub async fn unbilled_time_by_case(firm_id: i64) -> laravel::Result<Vec<(i64, i64, i64)>> {
    db::query!(
        "SELECT te.legal_case_id, sum(te.minutes)::bigint,
           sum(trunc((te.rate_cents_snapshot::numeric * te.minutes + 30) / 60))::bigint
         FROM time_entries te
         WHERE te.firm_id={firm_id} AND te.status='aprovado' AND te.billable AND te.invoice_id IS NULL
         GROUP BY te.legal_case_id"
    )
    .select_as::<(i64, i64, i64)>()
    .await
}

pub async fn expense_queue(firm_id: i64) -> laravel::Result<Vec<ExpenseQueueRow>> {
    let clients = db::query!(
        "SELECT DISTINCT lc.contact_id FROM case_expenses e
         JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
         JOIN contacts c ON c.firm_id=lc.firm_id AND c.id=lc.contact_id AND c.contact_type='client'
         WHERE e.firm_id={firm_id} AND e.invoice_id IS NULL AND e.status='registrada'
           AND e.funding_state='adiantada_escritorio_pendente' AND e.reimbursable
           AND EXISTS(SELECT 1 FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)
           ORDER BY lc.contact_id"
    )
    .select_as::<(i64,)>()
    .await?;
    let mut result = Vec::new();
    for (client_id,) in clients {
        collect_client_expenses(firm_id, client_id, &mut result).await?;
    }
    result.sort_by(compare_expense_rows);
    Ok(result)
}

/// Appends the client's unbilled reimbursable expenses that have both a case and a client name.
async fn collect_client_expenses(
    firm_id: i64,
    client_id: i64,
    result: &mut Vec<ExpenseQueueRow>,
) -> laravel::Result<()> {
    for expense in case_expenses::list_unbilled_reimbursable(firm_id, client_id).await? {
        if let (Some(legal_case_id), Some(client_name)) = (expense.legal_case_id, expense.contact_name) {
            result.push(ExpenseQueueRow {
                expense_id: expense.id,
                client_id,
                client_name,
                legal_case_id,
                case_label: expense.case_reference,
                incurred_on: expense.incurred_on,
                amount_cents: expense.amount_cents,
            });
        }
    }
    Ok(())
}

/// Orders queue rows by client name, client, case, incurred date and expense id.
fn compare_expense_rows(left: &ExpenseQueueRow, right: &ExpenseQueueRow) -> std::cmp::Ordering {
    (
        &left.client_name,
        left.client_id,
        left.legal_case_id,
        &left.incurred_on,
        left.expense_id,
    )
        .cmp(&(
            &right.client_name,
            right.client_id,
            right.legal_case_id,
            &right.incurred_on,
            right.expense_id,
        ))
}

pub async fn invoices(firm_id: i64) -> laravel::Result<Vec<InvoiceRow>> {
    invoices_of(firm_id, None).await
}

/// Every invoice of the firm, or only these.
pub(super) async fn invoices_of(firm_id: i64, only: Option<Vec<i64>>) -> laravel::Result<Vec<InvoiceRow>> {
    let all = only.is_none();
    // `IN ()` is not SQL; no invoice has id 0.
    let ids = only.filter(|ids| !ids.is_empty()).unwrap_or_else(|| vec![0]);
    db::query!(
        "SELECT i.id,i.client_contact_id,c.name AS client_name,c.is_company AS client_is_company,
         c.is_simples_nacional AS client_is_simples_nacional,i.status,i.invoice_number,i.issued_on::text AS issued_on,
         i.due_on::text AS due_on,i.competence_month::text AS competence_month,i.gross_cents::text AS gross_cents,
         i.expense_cents::text AS expense_cents,
         CASE WHEN i.irrf_calculated THEN i.irrf_cents::text END AS irrf_cents,CASE WHEN i.contributions_calculated THEN i.csll_cents::text END AS csll_cents,
         i.csrf_cents::text AS csrf_cents,i.iss_cents::text AS iss_cents,
         i.typed_withheld_cents::text AS typed_withheld_cents,
         i.net_cents::text AS net_cents,i.nsfe_number,i.nsfe_issued_on::text AS nsfe_issued_on,i.nsfe_xml_encrypted IS NOT NULL AS has_nsfe_xml
         ,(i.free_text_encrypted IS NOT NULL OR EXISTS (
             SELECT 1 FROM invoice_items ii WHERE ii.firm_id=i.firm_id AND ii.invoice_id=i.id AND ii.kind='manual'
           )) AS has_free_text
         FROM invoices i JOIN contacts c ON c.firm_id=i.firm_id AND c.id=i.client_contact_id
         WHERE i.firm_id={firm_id} AND ({all} OR i.id IN ({...ids})) ORDER BY i.created_at DESC,i.id DESC"
    )
    .select_as::<InvoiceRow>()
    .await
}

/// The items of a draft. `reader_id` reads the notes of the work done by themselves or in cases they are responsible
/// for, and every note with `all_notes`, as on the page that approves hours.
pub async fn draft_items(
    firm_id: i64,
    invoice_id: i64,
    (reader_id, all_notes): (i64, bool),
) -> laravel::Result<Vec<InvoiceItemRow>> {
    let rows = db::query!(
        "SELECT ii.id,ii.invoice_id,ii.kind,ii.description,ii.quantity_minutes,ii.amount_cents,
           te.worked_on::text AS worked_on,
           CASE WHEN {all_notes} OR fu.user_id={reader_id} OR lc.responsible_user_id={reader_id} THEN te.description END AS work_note,ii.time_entry_id,
           COALESCE(te.legal_case_id,ii.fee_case_id,e.legal_case_id) AS legal_case_id
         FROM invoice_items ii
         LEFT JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id
         LEFT JOIN firm_user fu ON fu.firm_id=te.firm_id AND fu.id=te.membership_id
         LEFT JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id
         LEFT JOIN case_expenses e ON e.firm_id=ii.firm_id AND e.id=ii.case_expense_id
         WHERE ii.firm_id={firm_id} AND ii.invoice_id={invoice_id} ORDER BY ii.id"
    )
    .select_as::<StoredInvoiceItem>()
    .await?;
    Ok(rows.into_iter().map(draft_item).collect())
}

fn draft_item(row: StoredInvoiceItem) -> InvoiceItemRow {
    // An unreadable text gives no words to a form, so the person starts with an empty field.
    let own_text = row.description.read("invoice_items", row.id).ok().flatten();
    InvoiceItemRow {
        id: row.id,
        invoice_id: row.invoice_id,
        kind: row.kind,
        has_own_text: own_text.is_some_and(|text| text != GENERIC_SERVICE),
        description: shown(&row.description, "invoice_items", row.id),
        quantity_minutes: row.quantity_minutes,
        amount_cents: row.amount_cents.to_string(),
        worked_on: row.worked_on,
        work_note: row
            .work_note
            .shown("time_entries", row.time_entry_id.unwrap_or_default()),
        legal_case_id: row.legal_case_id,
    }
}

//! Approved work that cannot be billed yet, and what it is missing (#519). With the two queues it covers everything
//! billable: nothing leaves the invoicing screen without a word.
use laravel::db;
use serde::Serialize;

#[derive(Debug, Serialize, db::FromRow)]
pub struct BlockedRow {
    /// `tempo` or `despesa`.
    pub kind: String,
    /// The time entry or the expense.
    pub id: i64,
    pub legal_case_id: i64,
    /// Ciphertext for a sealed case, as it is stored: the caller reads the case it may show.
    pub case_label: String,
    pub client_id: Option<i64>,
    pub client_name: Option<String>,
    /// `sem_contato`, `contato_lead` or `sem_comprovante`: the first thing to solve. `reembolso_desfeito`: the client was
    /// charged for a part of the expense, and the other party's refund of the rest was undone.
    pub missing: String,
    pub done_on: String,
    pub minutes: Option<i32>,
    pub amount_cents: String,
}

/// Hours that [`queue`](super::queue) and reimbursable expenses that [`expense_queue`](super::expense_queue) leave out.
pub async fn blocked(firm_id: i64) -> laravel::Result<Vec<BlockedRow>> {
    let mut rows = blocked_time(firm_id).await?;
    rows.extend(blocked_expenses(firm_id).await?);
    rows.extend(undone_refunds(firm_id).await?);
    Ok(rows)
}

async fn blocked_time(firm_id: i64) -> laravel::Result<Vec<BlockedRow>> {
    db::query!(
        "SELECT 'tempo' AS kind, te.id, lc.id AS legal_case_id, COALESCE(lc.case_number, lc.title) AS case_label,
           c.id AS client_id, c.name AS client_name,
           CASE WHEN c.id IS NULL THEN 'sem_contato' ELSE 'contato_lead' END AS missing,
           te.worked_on::text AS done_on, te.minutes,
           trunc((te.rate_cents_snapshot::numeric * te.minutes + 30) / 60)::bigint::text AS amount_cents
         FROM time_entries te JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id
         LEFT JOIN contacts c ON c.firm_id=lc.firm_id AND c.id=lc.contact_id
         WHERE te.firm_id={firm_id} AND te.status='aprovado' AND te.billable AND te.invoice_id IS NULL
           AND c.contact_type IS DISTINCT FROM 'client'
         ORDER BY c.name, lc.id, te.worked_on, te.id"
    )
    .select_as::<BlockedRow>()
    .await
}

async fn blocked_expenses(firm_id: i64) -> laravel::Result<Vec<BlockedRow>> {
    db::query!(
        "SELECT * FROM (
           SELECT 'despesa' AS kind, e.id, lc.id AS legal_case_id, COALESCE(lc.case_number, lc.title) AS case_label,
             c.id AS client_id, c.name AS client_name,
             CASE WHEN c.id IS NULL THEN 'sem_contato' WHEN c.contact_type<>'client' THEN 'contato_lead'
               WHEN NOT EXISTS(SELECT 1 FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)
               THEN 'sem_comprovante' END AS missing,
             e.incurred_on::text AS done_on, NULL::integer AS minutes,
             case_expense_outstanding_cents(e.firm_id,e.id)::text AS amount_cents
           FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
           LEFT JOIN contacts c ON c.firm_id=lc.firm_id AND c.id=lc.contact_id
           WHERE e.firm_id={firm_id} AND e.status='registrada' AND e.invoice_id IS NULL
             AND e.funding_state='adiantada_escritorio_pendente' AND e.reimbursable
             AND e.client_fund_statement_id IS NULL
             AND NOT EXISTS(SELECT 1 FROM case_expense_title_links l
               WHERE l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active)
             AND case_expense_outstanding_cents(e.firm_id,e.id)>0
         ) waiting WHERE missing IS NOT NULL ORDER BY client_name, legal_case_id, done_on, id"
    )
    .select_as::<BlockedRow>()
    .await
}

/// The client is the one who has the rest of the expense, also when the case has another client now.
async fn undone_refunds(firm_id: i64) -> laravel::Result<Vec<BlockedRow>> {
    db::query!(
        "SELECT * FROM (
           SELECT 'despesa' AS kind, e.id, lc.id AS legal_case_id, COALESCE(lc.case_number, lc.title) AS case_label,
             c.id AS client_id, c.name AS client_name, 'reembolso_desfeito' AS missing,
             e.incurred_on::text AS done_on, NULL::integer AS minutes,
             case_expense_difference_cents(e.firm_id,e.id,TRUE)::text AS amount_cents
           FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
           JOIN case_expense_title_links l ON l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active
           LEFT JOIN finance_title_links tl ON tl.firm_id=l.firm_id AND tl.title_id=l.title_id
           LEFT JOIN contacts c ON c.firm_id=tl.firm_id AND c.id=tl.contact_id
           WHERE e.firm_id={firm_id} AND EXISTS(SELECT 1 FROM case_expense_opponent_reimbursements op
             WHERE op.firm_id=e.firm_id AND op.expense_id=e.id)
         ) charged WHERE amount_cents<>'0' ORDER BY client_name, legal_case_id, done_on, id"
    )
    .select_as::<BlockedRow>()
    .await
}

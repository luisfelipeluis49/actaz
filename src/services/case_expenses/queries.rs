use laravel::db;

use super::helpers::expense_from_row;
use super::{Expense, ExpensePage, StoredExpense};

pub async fn list(
    firm_id: i64,
    user_id: i64,
    case_id: Option<i64>,
    contact_id: Option<i64>,
    status: Option<&str>,
    funding_state: Option<&str>,
    page: u32,
) -> laravel::Result<ExpensePage> {
    let page = page.max(1);
    let offset = i64::from(page.saturating_sub(1)) * 100;
    let totals = db::query!(
        "WITH visible_cases AS (
            SELECT lc.* FROM legal_cases lc
            WHERE lc.firm_id={firm_id}
              AND EXISTS (SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id
                          JOIN permissions p ON p.id=pp.permission_id
                          WHERE fu.firm_id=lc.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.view')
              AND (NOT lc.is_sealed
                   OR EXISTS (SELECT 1 FROM case_members cm WHERE cm.firm_id=lc.firm_id AND cm.legal_case_id=lc.id AND cm.user_id={user_id})
                   OR EXISTS (SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id
                              JOIN permissions p ON p.id=pp.permission_id
                              WHERE fu.firm_id=lc.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.all.view')
                   OR (NOT lc.strict_seal AND EXISTS (SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id
                              JOIN permissions p ON p.id=pp.permission_id
                              WHERE fu.firm_id=lc.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.sealed.manage')))
         )
         SELECT count(*)::bigint,COALESCE(sum(e.amount_cents),0)::bigint
         FROM case_expenses e JOIN visible_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
         WHERE e.firm_id={firm_id} AND ({case_id}::bigint IS NULL OR e.legal_case_id={case_id}::bigint)
           AND ({contact_id}::bigint IS NULL OR lc.contact_id={contact_id}::bigint)
           AND ({status}::text IS NULL OR e.status={status}::text)
           AND ({funding_state}::text IS NULL OR e.funding_state={funding_state}::text)"
    )
    .select_one_as::<(i64, i64)>()
    .await?
    .unwrap_or((0, 0));
    let rows = db::query!(
        "WITH visible_cases AS (
            SELECT lc.* FROM legal_cases lc
            WHERE lc.firm_id={firm_id}
              AND EXISTS (SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id
                          JOIN permissions p ON p.id=pp.permission_id
                          WHERE fu.firm_id=lc.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.view')
              AND (NOT lc.is_sealed
                   OR EXISTS (SELECT 1 FROM case_members cm WHERE cm.firm_id=lc.firm_id AND cm.legal_case_id=lc.id AND cm.user_id={user_id})
                   OR EXISTS (SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id
                              JOIN permissions p ON p.id=pp.permission_id
                              WHERE fu.firm_id=lc.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.all.view')
                   OR (NOT lc.strict_seal AND EXISTS (SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id
                              JOIN permissions p ON p.id=pp.permission_id
                              WHERE fu.firm_id=lc.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.sealed.manage')))
         )
         SELECT e.id,e.legal_case_id,
            CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number, lc.title) END AS case_reference,
            lc.contact_id,c.name AS contact_name,e.incurred_on::text AS incurred_on,e.amount_cents,
            (SELECT COALESCE(sum(
                CASE WHEN op.firm_entry_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_entries rev WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id) THEN op.firm_cents ELSE 0 END
            ),0)::bigint FROM case_expense_opponent_reimbursements op WHERE op.firm_id=e.firm_id AND op.expense_id=e.id) AS opponent_reimbursed_cents,
            e.category_id,fc.name AS category_name,e.description_encrypted AS description,e.supplier_encrypted AS supplier,
            e.reimbursable,e.funding_state,e.status,e.paid_on::text AS paid_on,
            (SELECT count(*) FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)::bigint AS receipt_count,
            l.title_id AS reimbursement_title_id
         FROM case_expenses e JOIN visible_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
         LEFT JOIN contacts c ON c.firm_id=lc.firm_id AND c.id=lc.contact_id
         JOIN finance_categories fc ON fc.firm_id=e.firm_id AND fc.id=e.category_id
         LEFT JOIN case_expense_title_links l ON l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active
         WHERE e.firm_id={firm_id} AND ({case_id}::bigint IS NULL OR e.legal_case_id={case_id}::bigint)
           AND ({contact_id}::bigint IS NULL OR lc.contact_id={contact_id}::bigint)
           AND ({status}::text IS NULL OR e.status={status}::text)
           AND ({funding_state}::text IS NULL OR e.funding_state={funding_state}::text)
         ORDER BY e.incurred_on DESC,e.id DESC LIMIT 100 OFFSET {offset}"
    )
    .select_as::<StoredExpense>()
    .await?;
    Ok(ExpensePage {
        items: rows
            .into_iter()
            .map(expense_from_row)
            .collect::<laravel::Result<Vec<_>>>()?,
        page,
        per_page: 100,
        total: totals.0,
        total_cents: totals.1.to_string(),
    })
}

pub async fn one(firm_id: i64, expense_id: i64) -> laravel::Result<Expense> {
    let row = db::query!(
        "SELECT e.id,e.legal_case_id,COALESCE(lc.case_number,lc.title) AS case_reference,lc.contact_id,c.name AS contact_name,
            e.incurred_on::text AS incurred_on,e.amount_cents,
            (SELECT COALESCE(sum(
                CASE WHEN op.firm_entry_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_entries rev WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id) THEN op.firm_cents ELSE 0 END
            ),0)::bigint FROM case_expense_opponent_reimbursements op WHERE op.firm_id=e.firm_id AND op.expense_id=e.id) AS opponent_reimbursed_cents,
            e.category_id,fc.name AS category_name,e.description_encrypted AS description,e.supplier_encrypted AS supplier,
            e.reimbursable,e.funding_state,e.status,e.paid_on::text AS paid_on,
            (SELECT count(*) FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)::bigint AS receipt_count,
            l.title_id AS reimbursement_title_id
         FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
         LEFT JOIN contacts c ON c.firm_id=lc.firm_id AND c.id=lc.contact_id
         JOIN finance_categories fc ON fc.firm_id=e.firm_id AND fc.id=e.category_id
         LEFT JOIN case_expense_title_links l ON l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active
         WHERE e.firm_id={firm_id} AND e.id={expense_id}"
    )
    .select_one_as::<StoredExpense>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    expense_from_row(row)
}

pub async fn has_active_payment_entry(firm_id: i64, expense_id: i64) -> laravel::Result<bool> {
    Ok(db::query!(
        "SELECT EXISTS(
        SELECT 1 FROM case_expense_payment_links p
        JOIN finance_entries e ON e.firm_id=p.firm_id AND e.id=p.entry_id
        WHERE p.firm_id={firm_id} AND p.expense_id={expense_id}
          AND NOT EXISTS(SELECT 1 FROM finance_entries r WHERE r.firm_id=e.firm_id AND r.reverses_entry_id=e.id)
    )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false))
}

pub async fn list_unbilled_reimbursable(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<Expense>> {
    // Eligibility is applied in SQL before ordering so older valid expenses are never hidden behind ineligible rows.
    let rows = db::query!(
        "SELECT e.id,e.legal_case_id,CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END AS case_reference,
            lc.contact_id,c.name AS contact_name,e.incurred_on::text AS incurred_on,
            case_expense_outstanding_cents(e.firm_id,e.id) AS amount_cents,
            (SELECT COALESCE(sum(op.firm_cents),0)::bigint FROM case_expense_opponent_reimbursements op
                WHERE op.firm_id=e.firm_id AND op.expense_id=e.id
                  AND op.firm_entry_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_entries rev WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id)) AS opponent_reimbursed_cents,
            e.category_id,fc.name AS category_name,e.description_encrypted AS description,e.supplier_encrypted AS supplier,
            e.reimbursable,e.funding_state,e.status,e.paid_on::text AS paid_on,
            (SELECT count(*) FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)::bigint AS receipt_count,
            NULL::bigint AS reimbursement_title_id
         FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
         LEFT JOIN contacts c ON c.firm_id=lc.firm_id AND c.id=lc.contact_id
         JOIN finance_categories fc ON fc.firm_id=e.firm_id AND fc.id=e.category_id
         WHERE e.firm_id={firm_id} AND lc.contact_id={contact_id} AND e.status='registrada' AND e.invoice_id IS NULL
           AND e.funding_state='adiantada_escritorio_pendente' AND e.reimbursable
           AND e.client_fund_statement_id IS NULL
           AND EXISTS(SELECT 1 FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)
           AND NOT EXISTS(SELECT 1 FROM case_expense_title_links l WHERE l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active)
           AND case_expense_outstanding_cents(e.firm_id,e.id)>0
         ORDER BY e.incurred_on,e.id"
    )
    .select_as::<StoredExpense>()
    .await?;
    rows.into_iter().map(expense_from_row).collect()
}

/// Every reimbursable expense that waits for an invoice, summed by case: (case, cents). That is what
/// [`list_unbilled_reimbursable`] lists for every client, and what still lacks a client or a receipt, as
/// `invoicing::blocked` shows it, with the differences of undone refunds. No description or supplier is read.
pub async fn unbilled_reimbursable_by_case(firm_id: i64) -> laravel::Result<Vec<(i64, i64)>> {
    db::query!(
        "SELECT legal_case_id, sum(cents)::bigint FROM (
         SELECT e.legal_case_id, case_expense_outstanding_cents(e.firm_id,e.id) AS cents
         FROM case_expenses e
         WHERE e.firm_id={firm_id} AND e.status='registrada' AND e.invoice_id IS NULL
           AND e.funding_state='adiantada_escritorio_pendente' AND e.reimbursable
           AND e.client_fund_statement_id IS NULL
           AND NOT EXISTS(SELECT 1 FROM case_expense_title_links l WHERE l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active)
           AND case_expense_outstanding_cents(e.firm_id,e.id)>0
         UNION ALL SELECT e.legal_case_id, case_expense_difference_cents(e.firm_id,e.id,TRUE)
         FROM case_expenses e
         WHERE e.firm_id={firm_id} AND EXISTS(SELECT 1 FROM case_expense_opponent_reimbursements op
             WHERE op.firm_id=e.firm_id AND op.expense_id=e.id)
         ) waiting WHERE cents>0 GROUP BY legal_case_id"
    )
    .select_as::<(i64, i64)>()
    .await
}

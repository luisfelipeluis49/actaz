use laravel::db::{self, FromRow};
use laravel::time::civil::Date;
use serde::Serialize;

use crate::support::lenient_encrypted::{LenientEncrypted, shown};

#[derive(Debug, Serialize, FromRow)]
pub struct FinanceTitle {
    pub id: i64,
    pub kind: String,
    pub category_id: i64,
    pub category_name: String,
    pub default_account_id: Option<i64>,
    pub description: String,
    pub document_number: Option<String>,
    pub issued_on: String,
    pub due_on: String,
    pub competence_month: String,
    pub amount_cents: String,
    pub paid_cents: String,
    pub outstanding_cents: String,
    pub status: String,
    pub overdue: bool,
    pub installment_index: Option<i16>,
    pub installment_total: Option<i16>,
    #[serde(skip)]
    pub contact_id: Option<i64>,
    pub contact_name: Option<String>,
    pub contact_email_available: bool,
    pub contact_phone_available: bool,
    #[serde(skip)]
    pub legal_case_id: Option<i64>,
    pub case_reference: Option<String>,
    /// True when the linked invoice was issued before `tax_start` without calculating PIS/COFINS/CSLL, and nobody
    /// typed the amount.
    pub contributions_not_calculated: bool,
    /// True when a person typed the federal withholding of the linked invoice. The amount is already less it.
    pub withholding_typed: bool,
}

#[derive(FromRow)]
struct StoredFinanceTitle {
    id: i64,
    kind: String,
    category_id: i64,
    category_name: String,
    default_account_id: Option<i64>,
    description: LenientEncrypted<String>,
    document_number: Option<String>,
    issued_on: String,
    due_on: String,
    competence_month: String,
    amount_cents: i64,
    paid_cents: i64,
    status: String,
    overdue: bool,
    installment_index: Option<i16>,
    installment_total: Option<i16>,
    contact_id: Option<i64>,
    contact_name: Option<String>,
    contact_email_available: bool,
    contact_phone_available: bool,
    legal_case_id: Option<i64>,
    case_reference: Option<String>,
    contributions_not_calculated: bool,
    withholding_typed: bool,
}

pub struct NewTitle<'a> {
    pub kind: &'a str,
    pub category_id: i64,
    pub default_account_id: Option<i64>,
    pub contact_id: Option<i64>,
    pub legal_case_id: Option<i64>,
    pub description: &'a str,
    pub document_number: Option<&'a str>,
    pub issued_on: &'a str,
    pub due_on: &'a str,
    pub competence_month: &'a str,
    pub amount_cents: i64,
    pub installments: u8,
    pub created_by: i64,
    pub audit_user_id: i64,
}

pub struct NewSettlement<'a> {
    pub account_id: i64,
    pub principal_cents: i64,
    pub acrescimo_cents: i64,
    pub desconto_cents: i64,
    pub paid_on: &'a str,
    pub created_by: i64,
    pub audit_user_id: i64,
}

#[derive(Debug, Serialize, FromRow)]
pub struct TitleSettlement {
    pub id: i64,
    pub title_id: i64,
    pub entry_id: i64,
    pub principal_cents: String,
    pub acrescimo_cents: String,
    pub desconto_cents: String,
    pub entry_amount_cents: String,
    pub paid_on: String,
    /// The day that the provider told, when the payment was booked later because its month was closed.
    pub provider_paid_on: Option<String>,
    pub reversed: bool,
}

#[derive(FromRow)]
struct StoredTitleSettlement {
    id: i64,
    title_id: i64,
    entry_id: i64,
    principal_cents: i64,
    acrescimo_cents: i64,
    desconto_cents: i64,
    entry_amount_cents: i64,
    paid_on: String,
    provider_paid_on: Option<String>,
    reversed: bool,
}

pub async fn title_settlements(firm_id: i64, kind: &str) -> laravel::Result<Vec<TitleSettlement>> {
    let rows = db::query!(
        "SELECT s.id,s.title_id,s.entry_id,s.principal_cents,s.acrescimo_cents,s.desconto_cents,
        e.amount_cents AS entry_amount_cents,s.paid_on::text AS paid_on,
        cs.provider_paid_on::text AS provider_paid_on,s.reversed_by_entry_id IS NOT NULL AS reversed
        FROM finance_title_settlements s JOIN finance_entries e ON e.firm_id=s.firm_id AND e.id=s.entry_id
        JOIN finance_titles t ON t.firm_id=s.firm_id AND t.id=s.title_id
        LEFT JOIN finance_charge_settlements cs ON cs.firm_id=s.firm_id AND cs.entry_id=s.entry_id AND cs.kind='receipt'
        WHERE s.firm_id={firm_id} AND t.kind={kind} ORDER BY s.paid_on DESC,s.id DESC"
    )
    .select_as::<StoredTitleSettlement>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| TitleSettlement {
            id: row.id,
            title_id: row.title_id,
            entry_id: row.entry_id,
            principal_cents: row.principal_cents.to_string(),
            acrescimo_cents: row.acrescimo_cents.to_string(),
            desconto_cents: row.desconto_cents.to_string(),
            entry_amount_cents: row.entry_amount_cents.to_string(),
            paid_on: row.paid_on,
            provider_paid_on: row.provider_paid_on,
            reversed: row.reversed,
        })
        .collect())
}

pub async fn titles(firm_id: i64, kind: &str) -> laravel::Result<Vec<FinanceTitle>> {
    titles_matching(firm_id, kind, None).await
}

/// The same rows as [`titles`], of these ids only: no other description is read.
pub async fn titles_by_id(firm_id: i64, kind: &str, ids: Vec<i64>) -> laravel::Result<Vec<FinanceTitle>> {
    titles_matching(firm_id, kind, Some(ids)).await
}

async fn titles_matching(firm_id: i64, kind: &str, only: Option<Vec<i64>>) -> laravel::Result<Vec<FinanceTitle>> {
    let all = only.is_none();
    // `IN ()` is not SQL; no title has id 0.
    let ids = only.filter(|ids| !ids.is_empty()).unwrap_or_else(|| vec![0]);
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    let rows = db::query!(
        "SELECT t.id, t.kind, t.category_id, c.name AS category_name, t.default_account_id, t.description,
         t.document_number, t.issued_on::text AS issued_on, t.due_on::text AS due_on,
         t.competence_month::text AS competence_month, t.amount_cents,
         COALESCE(sum(s.principal_cents) FILTER (WHERE s.reversed_by_entry_id IS NULL), 0)::bigint AS paid_cents,
         t.status, (t.due_on < {today}::date AND t.status NOT IN ('quitado','cancelado')) AS overdue,
         t.installment_index, t.installment_total, l.contact_id, ct.name AS contact_name,
         (ct.email IS NOT NULL) AS contact_email_available,(ct.phone IS NOT NULL) AS contact_phone_available,l.legal_case_id,
         NULL::text AS case_reference,
         EXISTS (SELECT 1 FROM invoices i WHERE i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND NOT i.contributions_calculated AND i.typed_withheld_cents IS NULL) AS contributions_not_calculated,
         EXISTS (SELECT 1 FROM invoices i WHERE i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND i.typed_withheld_cents IS NOT NULL) AS withholding_typed
         FROM finance_titles t JOIN finance_categories c ON c.firm_id=t.firm_id AND c.id=t.category_id
         LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
         LEFT JOIN contacts ct ON ct.firm_id=l.firm_id AND ct.id=l.contact_id
         LEFT JOIN finance_title_settlements s ON s.firm_id=t.firm_id AND s.title_id=t.id
         WHERE t.firm_id={firm_id} AND t.kind={kind} AND ({all} OR t.id IN ({...ids}))
         GROUP BY t.id,c.name,l.contact_id,ct.name,ct.email,ct.phone,l.legal_case_id
         ORDER BY t.due_on,t.id"
    )
    .select_as::<StoredFinanceTitle>()
    .await?;
    rows.into_iter().map(to_finance_title).collect()
}

/// Maps each finance title ID referenced by an invoice (`receivable_title_id` or `expense_receivable_title_id`)
/// to all legal case IDs linked via its `invoice_items` (`legal_case_id_snapshot`, `time_entries.legal_case_id`,
/// or `case_expenses.legal_case_id`). Used by MCP to exclude sealed-case invoice receivables unconditionally (#397).
pub async fn invoice_title_case_ids(
    firm_id: i64,
    title_ids: &[i64],
) -> laravel::Result<std::collections::HashMap<i64, Vec<i64>>> {
    if title_ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let pairs: Vec<(i64, i64)> = db::query!(
        "SELECT DISTINCT v.title_id, c.case_id
         FROM invoices i
         CROSS JOIN LATERAL (VALUES (i.receivable_title_id), (i.expense_receivable_title_id)) AS v(title_id)
         JOIN invoice_items ii ON ii.firm_id = i.firm_id AND ii.invoice_id = i.id
         LEFT JOIN time_entries te ON te.firm_id = ii.firm_id AND te.id = ii.time_entry_id
         LEFT JOIN case_expenses ce ON ce.firm_id = ii.firm_id AND ce.id = ii.case_expense_id
         CROSS JOIN LATERAL (VALUES (ii.legal_case_id_snapshot), (te.legal_case_id), (ce.legal_case_id)) AS c(case_id)
         WHERE i.firm_id = {firm_id}
           AND v.title_id IN ({...title_ids})
           AND c.case_id IS NOT NULL"
    )
    .select_as::<(i64, i64)>()
    .await?;

    let mut map: std::collections::HashMap<i64, Vec<i64>> = std::collections::HashMap::new();
    for (title_id, case_id) in pairs {
        map.entry(title_id).or_default().push(case_id);
    }
    Ok(map)
}

/// What clients still owe on open titles, net of settlements that were not reversed.
#[derive(Debug, PartialEq, Eq, FromRow)]
pub struct OpenReceivables {
    /// Falling due from `today` to `until`.
    pub due_cents: i64,
    pub due_count: i64,
    /// Due before `today`, whatever the age.
    pub overdue_cents: i64,
}

/// The firm's open receivables, with the same rules as [`titles`]: outstanding is the amount minus active
/// settlements, and overdue starts the day after the due date. One aggregate; no description is decrypted.
pub async fn open_receivables(firm_id: i64, today: Date, until: Date) -> laravel::Result<OpenReceivables> {
    db::query!(
        "SELECT COALESCE(sum(o.outstanding_cents) FILTER (WHERE o.due_on >= {today}), 0)::bigint AS due_cents,
                count(*) FILTER (WHERE o.due_on >= {today}) AS due_count,
                COALESCE(sum(o.outstanding_cents) FILTER (WHERE o.due_on < {today}), 0)::bigint AS overdue_cents
         FROM (
             SELECT t.due_on, t.amount_cents - COALESCE((
                 SELECT sum(s.principal_cents) FROM finance_title_settlements s
                 WHERE s.firm_id=t.firm_id AND s.title_id=t.id AND s.reversed_by_entry_id IS NULL
             ), 0) AS outstanding_cents
             FROM finance_titles t
             WHERE t.firm_id={firm_id} AND t.kind='receber' AND t.status IN ('aberto','parcial') AND t.due_on <= {until}
         ) o"
    )
    .select_one_as::<OpenReceivables>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

/// Open amounts of one kind of title, with the same rules as [`titles`].
#[derive(Debug, Default, PartialEq, Eq, FromRow)]
pub struct TitleBalance {
    pub kind: String,
    pub open_cents: i64,
    pub open_count: i64,
    /// Due before `today`.
    pub overdue_cents: i64,
    pub overdue_count: i64,
    /// Due from `today` to `soon`.
    pub soon_cents: i64,
    pub soon_count: i64,
}

/// What the firm has to receive and to pay, in one aggregate; no description is decrypted.
pub async fn title_balances(firm_id: i64, today: Date, soon: Date) -> laravel::Result<Vec<TitleBalance>> {
    db::query!(
        "SELECT o.kind,
            sum(o.outstanding_cents)::bigint AS open_cents, count(*) AS open_count,
            COALESCE(sum(o.outstanding_cents) FILTER (WHERE o.due_on < {today}), 0)::bigint AS overdue_cents,
            count(*) FILTER (WHERE o.due_on < {today}) AS overdue_count,
            COALESCE(sum(o.outstanding_cents) FILTER (WHERE o.due_on BETWEEN {today} AND {soon}), 0)::bigint AS soon_cents,
            count(*) FILTER (WHERE o.due_on BETWEEN {today} AND {soon}) AS soon_count
         FROM (
             SELECT t.kind, t.due_on, t.amount_cents - COALESCE((
                 SELECT sum(s.principal_cents) FROM finance_title_settlements s
                 WHERE s.firm_id=t.firm_id AND s.title_id=t.id AND s.reversed_by_entry_id IS NULL
             ), 0) AS outstanding_cents
             FROM finance_titles t WHERE t.firm_id={firm_id} AND t.status IN ('aberto','parcial')
         ) o GROUP BY o.kind"
    )
    .select_as::<TitleBalance>()
    .await
}

/// Converts a stored title to its response shape; the description is decrypted and the outstanding amount computed.
fn to_finance_title(row: StoredFinanceTitle) -> laravel::Result<FinanceTitle> {
    let outstanding = row
        .amount_cents
        .checked_sub(row.paid_cents)
        .ok_or_else(|| laravel::abort(500))?;
    Ok(FinanceTitle {
        id: row.id,
        kind: row.kind,
        category_id: row.category_id,
        category_name: row.category_name,
        default_account_id: row.default_account_id,
        description: shown(&row.description, "finance_titles", row.id),
        document_number: row.document_number,
        issued_on: row.issued_on,
        due_on: row.due_on,
        competence_month: row.competence_month,
        amount_cents: row.amount_cents.to_string(),
        paid_cents: row.paid_cents.to_string(),
        outstanding_cents: outstanding.to_string(),
        status: row.status,
        overdue: row.overdue,
        installment_index: row.installment_index,
        installment_total: row.installment_total,
        contact_id: row.contact_id,
        contact_name: row.contact_name,
        contact_email_available: row.contact_email_available,
        contact_phone_available: row.contact_phone_available,
        legal_case_id: row.legal_case_id,
        case_reference: row.case_reference,
        contributions_not_calculated: row.contributions_not_calculated,
        withholding_typed: row.withholding_typed,
    })
}

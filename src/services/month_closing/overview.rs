use laravel::db::{self, FromRow};
use laravel::time::ToSpan;
use laravel::time::civil::Date;
use serde::Serialize;

use crate::services::finance_books::{self, AutonomoRow, MonthResult};
use crate::services::signing::sha256_hex;
use crate::services::taxes::{self, TaxComputation};
use crate::support::lenient_encrypted::LenientEncrypted;
use crate::support::pseudonym::readable_name;

const LISTED_MONTHS: i64 = 12;

/// One of the last ended months.
#[derive(Debug, Serialize)]
pub struct MonthRow {
    /// `YYYY-MM`.
    pub month: String,
    pub closed: bool,
}

/// A closing, and who opened the month again.
#[derive(Debug, Serialize)]
pub struct Closing {
    pub month: String,
    pub closed_by: Option<String>,
    pub closed_at: String,
    pub reopened_by: Option<String>,
    pub reopened_at: Option<String>,
    pub reopen_reason: Option<String>,
}

#[derive(FromRow)]
struct StoredClosing {
    id: i64,
    month: String,
    closed_by: Option<String>,
    closed_at: String,
    reopened_by: Option<String>,
    reopened_at: Option<String>,
    reopen_reason: LenientEncrypted<String>,
}

/// The estimate in one line; the tax page has the rest.
#[derive(Debug, Serialize)]
pub struct Estimate {
    pub net_due_cents: String,
    pub calculated: bool,
}

/// What a person reads before closing a month.
#[derive(Debug, Serialize)]
pub struct MonthReview {
    pub month: String,
    pub closed: bool,
    pub result: MonthResult,
    /// Who paid an autônomo, for the Carnê-Leão. Empty for every other firm.
    pub payer_split: Vec<AutonomoRow>,
    pub estimate: Option<Estimate>,
    /// Bank lines of the month that are not reconciled.
    pub pending_lines: i64,
    /// Invoices of the month that were never issued.
    pub drafts: i64,
    /// Earlier months with movements that are still open, newest first.
    pub earlier_open: Vec<String>,
    pub digest: String,
}

/// The figures that closing a month freezes.
pub(super) struct Figures {
    pub(super) result: MonthResult,
    pub(super) payer_split: Option<Vec<AutonomoRow>>,
    pub(super) computation: Option<TaxComputation>,
}

impl Figures {
    pub(super) fn digest(&self) -> String {
        let tax = self
            .computation
            .as_ref()
            .map(TaxComputation::digest)
            .unwrap_or_default();
        let result = &self.result;
        let split = self.payer_split.iter().flatten();
        let split = split.map(|row| format!("{}:{}:{}", row.payer_type, row.direction, row.total_cents));
        let split = split.collect::<Vec<_>>().join(",");
        let text = [
            &result.month,
            &result.recognition,
            &result.income_cents,
            &result.expense_cents,
            &split,
            &tax,
        ]
        .map(String::as_str)
        .join("|");
        sha256_hex(text.as_bytes())
    }
}

/// An autônomo has no estimate of the firm's taxes.
pub(super) async fn has_estimate(firm_id: i64) -> laravel::Result<bool> {
    Ok(taxes::firm_fiscal(firm_id).await?.regime.is_some())
}

pub(super) async fn figures(firm_id: i64, month: Date) -> laravel::Result<Figures> {
    let label = taxes::month_label(month);
    let computation = if has_estimate(firm_id).await? {
        taxes::estimate(firm_id, month).await?.computation
    } else {
        None
    };
    Ok(Figures {
        result: finance_books::month_result(firm_id, &label).await?,
        payer_split: finance_books::payer_split(firm_id, &label).await?,
        computation,
    })
}

/// The figures of a closed month as they were closed; `None` while the month is open.
async fn stored_figures(firm_id: i64, month: Date) -> laravel::Result<Option<Figures>> {
    let day = month.to_string();
    let stored = db::query!(
        "SELECT recognition, income_cents, expense_cents, payer_split::text FROM finance_month_closures
         WHERE firm_id = {firm_id} AND month = {day}::date AND reopened_at IS NULL"
    )
    .select_one_as::<(String, i64, i64, Option<String>)>()
    .await?;
    let Some((recognition, income, expense, split)) = stored else {
        return Ok(None);
    };
    let result = MonthResult {
        month: taxes::month_label(month),
        recognition,
        income_cents: income.to_string(),
        expense_cents: expense.to_string(),
        result_cents: (i128::from(income) - i128::from(expense)).to_string(),
    };
    let payer_split = split
        .map(|rows| serde_json::from_str(&rows).map_err(|_| laravel::abort(500)))
        .transpose()?;
    let estimate = taxes::stored_estimate(firm_id, month).await?;
    Ok(Some(Figures {
        result,
        payer_split,
        computation: estimate.and_then(|estimate| estimate.computation),
    }))
}

/// The last twelve ended months, newest first.
pub async fn months(firm_id: i64) -> laravel::Result<Vec<MonthRow>> {
    let closed = crate::services::finance::closed_months(firm_id).await?;
    let current = taxes::current_month()?;
    (1..=LISTED_MONTHS)
        .map(|back| {
            let month = current.checked_sub(back.months()).map_err(|_| laravel::abort(500))?;
            Ok(MonthRow {
                month: taxes::month_label(month),
                closed: closed.contains(&month.to_string()),
            })
        })
        .collect()
}

pub async fn review(firm_id: i64, month: Date) -> laravel::Result<MonthReview> {
    let day = month.to_string();
    let stored = stored_figures(firm_id, month).await?;
    let closed = stored.is_some();
    let figures = match stored {
        Some(figures) => figures,
        None => figures(firm_id, month).await?,
    };
    let (pending_lines, drafts) = db::query!(
        "SELECT (SELECT count(*) FROM bank_statement_lines WHERE firm_id = {firm_id} AND status = 'pendente'
                 AND posted_on >= {day}::date AND posted_on < {day}::date + interval '1 month'),
                (SELECT count(*) FROM invoices WHERE firm_id = {firm_id} AND status = 'rascunho'
                 AND competence_month = {day}::date)"
    )
    .select_one_as::<(i64, i64)>()
    .await?
    .unwrap_or_default();
    Ok(MonthReview {
        month: taxes::month_label(month),
        closed,
        digest: figures.digest(),
        estimate: figures.computation.as_ref().map(|computation| Estimate {
            net_due_cents: computation.net_due_cents.to_string(),
            calculated: computation.not_calculated.is_none(),
        }),
        result: figures.result,
        payer_split: figures.payer_split.unwrap_or_default(),
        pending_lines,
        drafts,
        earlier_open: earlier_open(firm_id, &day).await?,
    })
}

/// A change in one of these still moves the balance, the twelve months of the Simples and the quarter of the month.
async fn earlier_open(firm_id: i64, day: &str) -> laravel::Result<Vec<String>> {
    let rows = db::query!(
        "SELECT to_char(m.month, 'YYYY-MM') FROM (
             SELECT date_trunc('month', occurred_on)::date AS month FROM finance_entries WHERE firm_id = {firm_id}
             UNION SELECT competence_month FROM finance_entries WHERE firm_id = {firm_id}
             UNION SELECT competence_month FROM finance_titles WHERE firm_id = {firm_id} AND status <> 'cancelado'
         ) m
         WHERE m.month < {day}::date AND NOT EXISTS (SELECT 1 FROM finance_month_closures c
             WHERE c.firm_id = {firm_id} AND c.month = m.month AND c.reopened_at IS NULL)
         ORDER BY m.month DESC"
    )
    .select_as::<(String,)>()
    .await?;
    Ok(rows.into_iter().map(|row| row.0).collect())
}

/// Closings and reopenings of the firm, newest first.
pub async fn history(firm_id: i64) -> laravel::Result<Vec<Closing>> {
    let rows = db::query!(
        "SELECT c.id, to_char(c.month, 'YYYY-MM') AS month,
            COALESCE(u.name, c.closed_by_pseudonym) AS closed_by,
            to_char(c.closed_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS closed_at,
            COALESCE(r.name, c.reopened_by_pseudonym) AS reopened_by,
            to_char(c.reopened_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS reopened_at,
            c.reopen_reason_encrypted AS reopen_reason
         FROM finance_month_closures c
         LEFT JOIN users u ON u.id = c.closed_by_user_id
         LEFT JOIN users r ON r.id = c.reopened_by_user_id
         WHERE c.firm_id = {firm_id} ORDER BY c.closed_at DESC, c.id DESC LIMIT 50"
    )
    .select_as::<StoredClosing>()
    .await?;
    Ok(rows.into_iter().map(Closing::from).collect())
}

impl From<StoredClosing> for Closing {
    fn from(row: StoredClosing) -> Self {
        Self {
            month: row.month,
            closed_by: row.closed_by.as_deref().map(readable_name),
            closed_at: row.closed_at,
            reopened_by: row.reopened_by.as_deref().map(readable_name),
            reopened_at: row.reopened_at,
            reopen_reason: row.reopen_reason.shown("finance_month_closures", row.id),
        }
    }
}

use std::collections::BTreeMap;
use std::str::FromStr;

use laravel::db::{self, FromRow};
use laravel::time::civil::{Date, Weekday};
use laravel::time::{Dates, ToSpan};
use serde::Serialize;

use crate::services::finance;
use crate::support::lenient_encrypted::{LenientEncrypted, shown};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CashFlowRow {
    pub period: String,
    pub bucket: String,
    pub realized_in_cents: String,
    pub realized_out_cents: String,
    pub projected_in_cents: String,
    pub projected_out_cents: String,
    pub personal_expense_cents: String,
    pub running_balance_cents: String,
}

#[derive(Default)]
struct FlowTotals {
    realized_in: i128,
    realized_out: i128,
    projected_in: i128,
    projected_out: i128,
    personal_expense: i128,
}

type GroupedFlows = BTreeMap<(String, String), FlowTotals>;

#[derive(FromRow)]
struct FlowEntry {
    amount_cents: i64,
    direction: String,
    occurred_on: String,
    nature: String,
}

#[derive(FromRow)]
struct FlowTitle {
    id: i64,
    amount_cents: i64,
    paid_cents: i64,
    kind: String,
    due_on: String,
    status: String,
    nature: String,
    category_code: String,
}

#[derive(FromRow, Serialize)]
pub struct AgingRow {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact_id: Option<i64>,
    pub client_name: Option<String>,
    pub due_on: String,
    pub overdue_days: i64,
    pub bucket: String,
    pub outstanding_cents: String,
    pub description: String,
    pub case_reference: Option<String>,
    #[serde(skip_serializing)]
    pub legal_case_id: Option<i64>,
}

#[derive(FromRow)]
struct StoredAgingRow {
    title_id: i64,
    contact_id: Option<i64>,
    client_name: Option<String>,
    due_on: String,
    overdue_days: i64,
    outstanding_cents: String,
    description: LenientEncrypted<String>,
    legal_case_id: Option<i64>,
}

/// The rows of `from` to `until`. The running balance starts from what the accounts hold today; when the period starts
/// later, it starts from what they are expected to hold by then.
pub async fn cash_flow(
    firm_id: i64,
    from: &str,
    until: &str,
    grouping: &str,
    account_id: Option<i64>,
) -> laravel::Result<Vec<CashFlowRow>> {
    let personal_allowed = personal_allowed(firm_id).await?;
    let today = finance::today()?;
    let entries = load_flow_entries(firm_id, from, until, account_id, personal_allowed).await?;
    let start = starting_balance(firm_id, from, account_id).await?;
    let mut grouped = GroupedFlows::new();
    add_realized_entries(&mut grouped, entries, personal_allowed, grouping)?;
    let forecast = Forecast::load(firm_id, today, from, until, account_id).await?;
    forecast.add_to(&mut grouped, personal_allowed, grouping)?;
    Ok(cash_flow_rows(grouped, start))
}

/// What the accounts hold today, or are expected to hold when the period starts after today. A period in which nothing
/// moves has no row, and this is all there is to say about it.
pub async fn starting_balance(firm_id: i64, from: &str, account_id: Option<i64>) -> laravel::Result<i128> {
    let today = finance::today()?;
    let held = current_account_balance(firm_id, account_id, today).await?;
    let first = Date::from_str(from).map_err(|_| laravel::abort(500))?;
    if first <= today {
        return Ok(held);
    }
    let eve = first.yesterday().map_err(|_| laravel::abort(500))?.to_string();
    let forecast = Forecast::load(firm_id, today, &today.to_string(), &eve, account_id).await?;
    Ok(held + forecast.net(personal_allowed(firm_id).await?)?)
}

async fn personal_allowed(firm_id: i64) -> laravel::Result<bool> {
    let allowed = db::query!("SELECT legal_form='autonomo_pf' FROM firms WHERE id={firm_id}")
        .scalar::<bool>()
        .await?;
    Ok(allowed.unwrap_or(false))
}

/// What is expected between two days: entries booked ahead and open titles.
struct Forecast {
    booked_ahead: Vec<FlowEntry>,
    titles: Vec<FlowTitle>,
}

impl Forecast {
    async fn load(
        firm_id: i64,
        today: Date,
        from: &str,
        until: &str,
        account_id: Option<i64>,
    ) -> laravel::Result<Self> {
        Ok(Self {
            booked_ahead: load_entries_ahead(firm_id, today, from, until, account_id).await?,
            titles: load_flow_titles(firm_id, from, until, account_id).await?,
        })
    }

    fn add_to(self, grouped: &mut GroupedFlows, personal_allowed: bool, grouping: &str) -> laravel::Result<()> {
        add_entries_ahead(grouped, self.booked_ahead, grouping)?;
        add_projected_titles(grouped, self.titles, personal_allowed, grouping)
    }

    /// What it adds to the balance, by the same rules as the rows.
    fn net(self, personal_allowed: bool) -> laravel::Result<i128> {
        let mut grouped = GroupedFlows::new();
        self.add_to(&mut grouped, personal_allowed, "month")?;
        Ok(grouped.values().map(|row| row.projected_in - row.projected_out).sum())
    }
}

/// Entries that have happened, up to today.
async fn load_flow_entries(
    firm_id: i64,
    from: &str,
    until: &str,
    account_id: Option<i64>,
    personal_allowed: bool,
) -> laravel::Result<Vec<FlowEntry>> {
    let outside = finance::OUTSIDE_FORECAST.to_vec();
    let today = finance::today()?;
    db::query!(
        "SELECT e.amount_cents, e.direction, e.occurred_on::text AS occurred_on,c.nature
        FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
        WHERE e.firm_id={firm_id} AND e.occurred_on BETWEEN {from}::date AND {until}::date
          AND e.occurred_on<={today}::date AND ({account_id}::bigint IS NULL OR e.account_id={account_id})
          AND c.nature NOT IN ({...outside})
          AND (c.nature <> 'despesa_pessoal' OR {personal_allowed})"
    )
    .select_as::<FlowEntry>()
    .await
}

/// Entries dated after today: they are part of the forecast, not of today's balance. They follow the same rule as
/// [`current_account_balance`], so the forecast loses nothing: personal expenses count, money held for clients does not,
/// and a transfer only counts for one account alone or when it goes to an account of clients' money.
async fn load_entries_ahead(
    firm_id: i64,
    today: Date,
    from: &str,
    until: &str,
    account_id: Option<i64>,
) -> laravel::Result<Vec<FlowEntry>> {
    db::query!(
        "SELECT e.amount_cents, e.direction, e.occurred_on::text AS occurred_on,c.nature
        FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
        JOIN finance_accounts a ON a.firm_id=e.firm_id AND a.id=e.account_id
        WHERE e.firm_id={firm_id} AND e.occurred_on BETWEEN {from}::date AND {until}::date
          AND e.occurred_on>{today}::date AND ({account_id}::bigint IS NULL OR e.account_id={account_id})
          AND a.kind<>'transitoria_terceiros' AND c.nature<>'passivo_terceiros'
          AND ({account_id}::bigint IS NOT NULL OR c.nature<>'transferencia' OR EXISTS (
              SELECT 1 FROM finance_entries o JOIN finance_accounts oa ON oa.firm_id=o.firm_id AND oa.id=o.account_id
              WHERE o.firm_id=e.firm_id AND o.transfer_group_id=e.transfer_group_id AND oa.kind='transitoria_terceiros'))"
    )
    .select_as::<FlowEntry>()
    .await
}

async fn load_flow_titles(
    firm_id: i64,
    from: &str,
    until: &str,
    account_id: Option<i64>,
) -> laravel::Result<Vec<FlowTitle>> {
    let outside = finance::OUTSIDE_FORECAST.to_vec();
    db::query!("SELECT t.id,t.amount_cents,COALESCE(sum(s.principal_cents) FILTER (WHERE s.reversed_by_entry_id IS NULL),0)::bigint AS paid_cents,
        t.kind,t.due_on::text AS due_on,t.status,c.nature,c.code AS category_code
        FROM finance_titles t JOIN finance_categories c ON c.firm_id=t.firm_id AND c.id=t.category_id
        LEFT JOIN finance_title_settlements s ON s.firm_id=t.firm_id AND s.title_id=t.id
        WHERE t.firm_id={firm_id} AND t.due_on BETWEEN {from}::date AND {until}::date
          AND ({account_id}::bigint IS NULL OR t.default_account_id={account_id})
          AND c.nature NOT IN ({...outside})
        GROUP BY t.id,c.nature,c.code ORDER BY t.due_on,t.id")
        .select_as::<FlowTitle>().await
}

/// What the selected accounts hold at the end of `today`, excluding money held for third parties. An entry dated later
/// has not happened yet.
pub async fn current_account_balance(firm_id: i64, account_id: Option<i64>, today: Date) -> laravel::Result<i128> {
    let balance = db::query!(
        "SELECT COALESCE(sum(CASE WHEN a.kind='transitoria_terceiros' THEN 0
                ELSE a.opening_balance_cents+COALESCE(own.balance_cents,0) END),0)::text
        FROM finance_accounts a
        LEFT JOIN LATERAL (
            SELECT sum(CASE WHEN e.direction='entrada' THEN e.amount_cents ELSE -e.amount_cents END) AS balance_cents
            FROM finance_entries e JOIN finance_categories c ON c.firm_id=e.firm_id AND c.id=e.category_id
            WHERE e.firm_id=a.firm_id AND e.account_id=a.id AND e.occurred_on<={today}::date AND c.nature<>'passivo_terceiros'
        ) own ON TRUE
        WHERE a.firm_id={firm_id} AND ({account_id}::bigint IS NULL OR a.id={account_id})"
    )
    .scalar::<String>()
    .await?;
    Ok(balance.unwrap_or_else(|| "0".into()).parse::<i128>().unwrap_or(0))
}

fn add_entries_ahead(grouped: &mut GroupedFlows, entries: Vec<FlowEntry>, grouping: &str) -> laravel::Result<()> {
    for entry in entries {
        let date = Date::from_str(&entry.occurred_on).map_err(|_| laravel::abort(500))?;
        let slot = grouped
            .entry((period_key(date, grouping), "Projetado".into()))
            .or_default();
        if entry.direction == "entrada" {
            slot.projected_in += i128::from(entry.amount_cents);
        } else {
            slot.projected_out += i128::from(entry.amount_cents);
        }
    }
    Ok(())
}

fn add_realized_entries(
    grouped: &mut GroupedFlows,
    entries: Vec<FlowEntry>,
    personal_allowed: bool,
    grouping: &str,
) -> laravel::Result<()> {
    for entry in entries {
        let date = Date::from_str(&entry.occurred_on).map_err(|_| laravel::abort(500))?;
        let key = period_key(date, grouping);
        let personal = personal_allowed && entry.nature == "despesa_pessoal";
        let slot = grouped
            .entry((key, if personal { "Pessoal" } else { "Realizado" }.into()))
            .or_default();
        let amount = i128::from(entry.amount_cents);
        if personal {
            slot.personal_expense += if entry.direction == "entrada" { -amount } else { amount };
        } else if entry.direction == "entrada" {
            slot.realized_in += amount;
        } else {
            slot.realized_out += amount;
        }
    }
    Ok(())
}

fn add_projected_titles(
    grouped: &mut GroupedFlows,
    titles: Vec<FlowTitle>,
    personal_allowed: bool,
    grouping: &str,
) -> laravel::Result<()> {
    let today = finance::today()?;
    for title in titles {
        if !matches!(title.status.as_str(), "aberto" | "parcial") {
            continue;
        }
        let due = Date::from_str(&title.due_on).map_err(|_| laravel::abort(500))?;
        let outstanding = title.amount_cents.saturating_sub(title.paid_cents);
        if outstanding <= 0 {
            continue;
        }
        let overdue = due < today;
        let (key, bucket) = if overdue {
            ("Vencidos".to_owned(), "Vencidos")
        } else {
            (period_key(due, grouping), "Projetado")
        };
        let slot = grouped.entry((key, bucket.into())).or_default();
        if title.kind == "receber" {
            slot.projected_in += i128::from(outstanding);
        } else if personal_allowed && title.nature == "despesa_pessoal" {
            slot.personal_expense += i128::from(outstanding);
        } else {
            slot.projected_out += i128::from(outstanding);
        }
        let _ = (title.id, title.category_code);
    }
    Ok(())
}

/// Sorts overdue buckets first, then walks the running balance across the grouped periods.
fn cash_flow_rows(grouped: GroupedFlows, current: i128) -> Vec<CashFlowRow> {
    let mut balance = current;
    let mut rows = grouped.into_iter().collect::<Vec<_>>();
    rows.sort_by_key(|((period, bucket), _)| {
        if bucket == "Vencidos" {
            (0, String::new())
        } else {
            (1, period.clone())
        }
    });
    rows.into_iter()
        .map(|((period, bucket), row)| {
            balance += row.projected_in - row.projected_out;
            CashFlowRow {
                period,
                bucket,
                realized_in_cents: row.realized_in.to_string(),
                realized_out_cents: row.realized_out.to_string(),
                projected_in_cents: row.projected_in.to_string(),
                projected_out_cents: row.projected_out.to_string(),
                personal_expense_cents: row.personal_expense.to_string(),
                running_balance_cents: balance.to_string(),
            }
        })
        .collect()
}

fn period_key(date: Date, grouping: &str) -> String {
    match grouping {
        "month" => format!("{:04}-{:02}", date.year(), date.month()),
        "week" => {
            let offset = match date.weekday() {
                Weekday::Monday => 0,
                Weekday::Tuesday => 1,
                Weekday::Wednesday => 2,
                Weekday::Thursday => 3,
                Weekday::Friday => 4,
                Weekday::Saturday => 5,
                Weekday::Sunday => 6,
            };
            date.checked_sub(offset.days())
                .unwrap_or(date)
                .format("%Y-%m-%d")
                .to_string()
        }
        _ => date.to_string(),
    }
}

/// The delinquency range of a title this many days overdue.
pub fn aging_bucket(overdue_days: i64) -> &'static str {
    match overdue_days {
        ..=30 => "1–30",
        31..=60 => "31–60",
        61..=90 => "61–90",
        _ => ">90",
    }
}

/// What [`aging`] adds up to in each range, in one query that reads no description.
pub async fn aging_totals(firm_id: i64, today: Date) -> laravel::Result<BTreeMap<&'static str, i64>> {
    let days = db::query!(
        "SELECT o.overdue_days, sum(o.outstanding_cents)::bigint
         FROM (
             SELECT ({today}::date-t.due_on)::bigint AS overdue_days, t.amount_cents - COALESCE((
                 SELECT sum(s.principal_cents) FROM finance_title_settlements s
                 WHERE s.firm_id=t.firm_id AND s.title_id=t.id AND s.reversed_by_entry_id IS NULL
             ), 0) AS outstanding_cents
             FROM finance_titles t
             WHERE t.firm_id={firm_id} AND t.kind='receber' AND t.status IN ('aberto','parcial') AND t.due_on<{today}::date
         ) o GROUP BY o.overdue_days"
    )
    .select_as::<(i64, i64)>()
    .await?;
    let mut totals = BTreeMap::new();
    for (overdue_days, cents) in days {
        *totals.entry(aging_bucket(overdue_days)).or_insert(0) += cents;
    }
    Ok(totals)
}

pub async fn aging(firm_id: i64, today: Date) -> laravel::Result<Vec<AgingRow>> {
    let rows = db::query!("SELECT t.id AS title_id,l.contact_id,c.name AS client_name,t.due_on::text AS due_on,
        ({today}::date-t.due_on)::bigint AS overdue_days,
        (t.amount_cents-COALESCE(sum(s.principal_cents) FILTER (WHERE s.reversed_by_entry_id IS NULL),0))::text AS outstanding_cents,
        t.description,l.legal_case_id
        FROM finance_titles t LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
        LEFT JOIN contacts c ON c.firm_id=l.firm_id AND c.id=l.contact_id
        LEFT JOIN finance_title_settlements s ON s.firm_id=t.firm_id AND s.title_id=t.id
        WHERE t.firm_id={firm_id} AND t.kind='receber' AND t.status IN ('aberto','parcial') AND t.due_on<{today}::date
        GROUP BY t.id,l.contact_id,c.name,l.legal_case_id ORDER BY c.name,t.due_on,t.id")
        .select_as::<StoredAgingRow>().await?;
    Ok(rows
        .into_iter()
        .map(|row| AgingRow {
            title_id: Some(row.title_id),
            contact_id: row.contact_id,
            client_name: row.client_name.or_else(|| Some("Sem cliente vinculado".into())),
            due_on: row.due_on,
            overdue_days: row.overdue_days,
            bucket: aging_bucket(row.overdue_days).to_owned(),
            outstanding_cents: row.outstanding_cents,
            description: shown(&row.description, "finance_titles", row.title_id),
            case_reference: None,
            legal_case_id: row.legal_case_id,
        })
        .collect())
}

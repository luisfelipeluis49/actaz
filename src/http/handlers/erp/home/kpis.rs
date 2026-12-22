//! The six indicators at the top of Início. Every series has seven days, oldest first, with zeros for empty days.

use laravel::db::{self, Condition, col};
use laravel::time::{Dates, ToSpan, civil};
use serde::Serialize;

use super::{Viewer, block};
use crate::http::handlers::agenda::week_of;
use crate::http::handlers::erp::publication_ops::PublicationOpsWidget;
use crate::http::handlers::erp::timesheets;
use crate::http::handlers::law::publications;
use crate::http::handlers::law::stagnation_alerts::DashboardSummary;
use crate::models::{Deadline, FinancePolicy};
use crate::services::finance;

const SERIES_DAYS: usize = 7;
/// Thirty days including today, like the seven days of the fatal deadlines.
const LAST_RECEIVABLE_DAY: i64 = 29;

#[derive(Serialize)]
pub struct Kpis {
    fatal_deadlines: Option<FatalDeadlines>,
    new_publications: Option<NewPublications>,
    hours_week: Option<HoursWeek>,
    receivables_30d: Option<Receivables>,
    /// Pending publication reviews of deadlines assigned to the user (#91): the reviews `publication_ops` lists.
    reviews_pending: Option<Total>,
    /// The user's open stagnation alerts as responsible lawyer (#31): the count of `stagnation_alerts`.
    stalled_cases: Option<Total>,
}

#[derive(Serialize)]
struct FatalDeadlines {
    /// Fatal in the next seven days, including today.
    count: i64,
    /// Open with a fatal date before today; not part of `count`.
    overdue: i64,
    /// The next fatal date from today on, even beyond the seven days.
    next_date: Option<civil::Date>,
    days: Vec<DayCount>,
}

#[derive(Serialize)]
struct NewPublications {
    /// The "Novas" of the inbox: waiting for triage and never opened, whatever their date.
    count: i64,
    /// Those made available in the last seven days, including today.
    days: Vec<DayCount>,
}

#[derive(Serialize)]
struct HoursWeek {
    minutes: i64,
    /// Monday to Sunday.
    days: Vec<DayMinutes>,
}

#[derive(Serialize)]
struct Receivables {
    /// Outstanding on titles due in the next thirty days, including today.
    amount_cents: i64,
    /// Outstanding on titles due before today; not part of `amount_cents`.
    overdue_cents: i64,
    /// How many titles make up `amount_cents`.
    count: i64,
}

#[derive(Serialize)]
struct Total {
    count: u64,
}

#[derive(Serialize)]
struct DayCount {
    date: civil::Date,
    count: i64,
}

#[derive(Serialize)]
struct DayMinutes {
    date: civil::Date,
    minutes: i64,
}

pub async fn load(
    viewer: &Viewer<'_>,
    stagnation_alerts: Option<&DashboardSummary>,
    publication_ops: Option<&PublicationOpsWidget>,
) -> Kpis {
    Kpis {
        fatal_deadlines: block(fatal_deadlines(viewer).await),
        new_publications: block(new_publications(viewer).await),
        hours_week: block(hours_week(viewer).await),
        receivables_30d: block(receivables(viewer).await),
        reviews_pending: publication_ops.map(|widget| Total {
            count: widget.my_pending_reviews as u64,
        }),
        stalled_cases: stagnation_alerts.map(|summary| Total {
            count: summary.open_count(),
        }),
    }
}

async fn fatal_deadlines(viewer: &Viewer<'_>) -> laravel::Result<Option<FatalDeadlines>> {
    if !viewer.sees_deadlines {
        return Ok(None);
    }
    let open = Deadline::open_visible_to(viewer.user.id, viewer.firm_id);
    let by_date = count_by_date("deadlines", "fatal_deadline", open).await?;
    let days = count_series(viewer.today, &by_date);
    Ok(Some(FatalDeadlines {
        count: days.iter().map(|day| day.count).sum(),
        overdue: by_date
            .iter()
            .filter(|(date, _)| *date < viewer.today)
            .map(|(_, count)| count)
            .sum(),
        next_date: by_date.iter().map(|(date, _)| *date).find(|date| *date >= viewer.today),
        days,
    }))
}

async fn new_publications(viewer: &Viewer<'_>) -> laravel::Result<Option<NewPublications>> {
    if !viewer.sees_publications {
        return Ok(None);
    }
    let unread = publications::scope(viewer.user.id, viewer.firm_id, "new");
    let by_date = count_by_date("publications", "availability_date", unread).await?;
    let first_day = viewer.today.minus(6.days());
    Ok(Some(NewPublications {
        count: by_date.iter().map(|(_, count)| count).sum(),
        days: count_series(first_day, &by_date),
    }))
}

async fn hours_week(viewer: &Viewer<'_>) -> laravel::Result<Option<HoursWeek>> {
    if !timesheets::can_access_entries(viewer.user, viewer.firm_id).await? {
        return Ok(None);
    }
    let (monday, sunday) = week_of(viewer.today);
    let logged = timesheets::minutes_by_day(viewer.member, monday, sunday).await?;
    let days: Vec<DayMinutes> = seven_days(monday, &logged)
        .map(|(date, minutes)| DayMinutes { date, minutes })
        .collect();
    Ok(Some(HoursWeek {
        minutes: days.iter().map(|day| day.minutes).sum(),
        days,
    }))
}

async fn receivables(viewer: &Viewer<'_>) -> laravel::Result<Option<Receivables>> {
    if !FinancePolicy::view(viewer.user, viewer.firm_id).await {
        return Ok(None);
    }
    let until = viewer.today.plus(LAST_RECEIVABLE_DAY.days());
    let open = finance::open_receivables(viewer.firm_id, viewer.today, until).await?;
    Ok(Some(Receivables {
        amount_cents: open.due_cents,
        overdue_cents: open.overdue_cents,
        count: open.due_count,
    }))
}

/// How many rows of `table` match, by the value of `date_column`, oldest first.
async fn count_by_date(
    table: &'static str,
    date_column: &'static str,
    condition: Condition,
) -> laravel::Result<Vec<(civil::Date, i64)>> {
    db::table(table)
        .filter(condition)
        .select((date_column, col("*").count().alias("total")))
        .group_by([date_column])
        .order_by(date_column)
        .get()
        .await
}

fn count_series(start: civil::Date, totals: &[(civil::Date, i64)]) -> Vec<DayCount> {
    seven_days(start, totals)
        .map(|(date, count)| DayCount { date, count })
        .collect()
}

/// Seven days from `start`, each with its total, or zero.
fn seven_days(start: civil::Date, totals: &[(civil::Date, i64)]) -> impl Iterator<Item = (civil::Date, i64)> {
    start.series(1.day()).take(SERIES_DAYS).map(|day| {
        let total = totals.iter().find(|(date, _)| *date == day);
        (day, total.map_or(0, |(_, total)| *total))
    })
}

//! The court events of the agenda on their own, for who needs only them.

use laravel::time::civil;

use super::AgendaScope;
use super::items::{AgendaItem, collect_expert_examination_dates, collect_hearings, sort};

/// Only the hearings and expert examinations, sorted by date.
pub async fn collect_court_events(
    scope: &AgendaScope,
    start: civil::Date,
    end: civil::Date,
) -> laravel::Result<Vec<AgendaItem>> {
    let mut items = collect_hearings(scope, start, end).await?;
    items.extend(collect_expert_examination_dates(scope, start, end).await?);
    sort(&mut items);
    Ok(items)
}

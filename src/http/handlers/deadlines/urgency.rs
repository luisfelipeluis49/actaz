//! How close an open deadline is, on the calendar of its court. One rule for the Prazos page and Início (#392).

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use laravel::time::civil;
use serde::Serialize;

use crate::models::Deadline;
use crate::models::deadline::court_calendar;
use crate::support::deadlines::{CourtRef, add_business_days};

const UPCOMING_BUSINESS_DAYS: u32 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Urgency {
    /// The fatal date has passed.
    Overdue,
    /// The fatal date is today.
    Today,
    /// Fatal within the next five business days of its court.
    Upcoming,
    Later,
}

/// Rates deadlines against one day. The horizon of each court is computed once.
pub struct UrgencyScale {
    firm_id: i64,
    today: civil::Date,
    horizons: HashMap<Option<String>, civil::Date>,
}

impl UrgencyScale {
    pub fn new(firm_id: i64, today: civil::Date) -> Self {
        Self {
            firm_id,
            today,
            horizons: HashMap::new(),
        }
    }

    pub async fn rate(&mut self, deadline: &Deadline) -> laravel::Result<Urgency> {
        let fatal = deadline.fatal_deadline;
        if fatal < self.today {
            return Ok(Urgency::Overdue);
        }
        if fatal == self.today {
            return Ok(Urgency::Today);
        }
        match fatal <= self.horizon(deadline.court_ref.as_deref()).await? {
            true => Ok(Urgency::Upcoming),
            false => Ok(Urgency::Later),
        }
    }

    /// The fifth business day after today at this court.
    async fn horizon(&mut self, court_ref: Option<&str>) -> laravel::Result<civil::Date> {
        let slot = match self.horizons.entry(court_ref.map(str::to_owned)) {
            Entry::Occupied(found) => return Ok(*found.get()),
            Entry::Vacant(slot) => slot,
        };
        let court = court_ref.and_then(CourtRef::parse).unwrap_or_default();
        let calendar = court_calendar(self.firm_id, &court, self.today).await?;
        let horizon = add_business_days(&calendar, &court, self.today, UPCOMING_BUSINESS_DAYS).unwrap_or(self.today);
        Ok(*slot.insert(horizon))
    }
}

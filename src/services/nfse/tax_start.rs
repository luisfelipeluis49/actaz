//! The day the new consumption taxes start: one date for the note, the invoice and every text about it (#473, ADR 0086).

use std::sync::{Arc, RwLock};

/// LC 214/2025 set 2027-01-01. On 2026-12-21 the Supreme Court approved an agreement (ADIs 8053 and 8071) that moves
/// CBS and the new IBS rates to 2027-03-01 and keeps PIS and COFINS until 2027-02-28. The decision is in force, but the
/// plenary still has to vote on it, without a date. If the plenary changes the day, change it here and nowhere else.
/// It must be the first day of a month, because an invoice knows only the month of its services.
const RULES_START: TaxStart = TaxStart("2027-03-01");

/// First day of the new rules, as `YYYY-MM-DD`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaxStart(&'static str);

impl TaxStart {
    /// The new rules apply to `date` (`YYYY-MM-DD`).
    pub fn covers(self, date: &str) -> bool {
        date >= self.0
    }

    pub const fn date(self) -> &'static str {
        self.0
    }

    /// `dd/mm/aaaa`, for the texts on screen.
    pub fn br(self) -> String {
        self.0.split('-').rev().collect::<Vec<_>>().join("/")
    }
}

/// Another start date for one application, so that a test can prove that everything follows it.
#[derive(Clone, Default)]
pub struct TaxStartOverride(Arc<RwLock<Option<TaxStart>>>);

impl TaxStartOverride {
    /// # Panics
    /// When `date` is not the first day of a month.
    pub fn set(&self, date: &'static str) {
        assert!(
            date.len() == 10 && date.ends_with("-01"),
            "the rules start on the first day of a month"
        );
        if let Ok(mut start) = self.0.write() {
            *start = Some(TaxStart(date));
        }
    }
}

pub async fn tax_start() -> laravel::Result<TaxStart> {
    let changed = laravel::container::resolve::<TaxStartOverride>().await?;
    Ok(changed.0.read().ok().and_then(|start| *start).unwrap_or(RULES_START))
}

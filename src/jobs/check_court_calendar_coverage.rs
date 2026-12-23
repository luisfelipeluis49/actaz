use laravel::queue::{Queueable, job};

use crate::services::calendar_refresh;

/// Periodic check for next year's court calendar coverage (#102).
/// Notifies active firm members with `law.calendar.manage` idempotently when any active court lacks a
/// `court_calendar_years` row or has pending suggestions for `year + 1`.
#[derive(Queueable)]
pub struct CheckCourtCalendarCoverage;

#[job(name = "app::jobs::check_court_calendar_coverage::CheckCourtCalendarCoverage")]
impl CheckCourtCalendarCoverage {
    pub async fn handle(self) -> laravel::Result<()> {
        let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
        let report = calendar_refresh::check_next_year_calendar_coverage(today).await?;

        tracing::info!(
            next_year = report.next_year,
            firms_checked = report.firms_checked,
            notifications_sent = report.notifications_sent,
            "Court calendar coverage check finished"
        );

        Ok(())
    }
}

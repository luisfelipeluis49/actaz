use laravel::queue::{Queueable, job};

use crate::config::services::TjspCalendar;
use crate::services::tjsp_calendar;

/// Daily TJSP calendar import (#25): current and next year, as suggestions only. Off unless
/// `TJSP_CALENDAR_IMPORT_ENABLED=true`.
#[derive(Queueable)]
pub struct ImportTjspCalendar;

#[job(name = "app::jobs::import_tjsp_calendar::ImportTjspCalendar")]
impl ImportTjspCalendar {
    pub async fn handle(self) -> laravel::Result<()> {
        let config = laravel::config().section::<TjspCalendar>().clone();
        let year = laravel::now().in_tz("America/Sao_Paulo")?.date().year();
        let report = tjsp_calendar::import(&config, &[year, year + 1]).await?;

        tracing::info!(
            created = report.created,
            duplicates = report.duplicates,
            art_220_dropped = report.art_220_dropped,
            unparseable = report.unparseable,
            "TJSP calendar import finished"
        );

        Ok(())
    }
}

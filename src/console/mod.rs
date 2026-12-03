mod inspire;
mod sealed_keys;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.command("inspire").hourly();
    // Court calendar (#25): suggestions only; the job returns early unless TJSP_CALENDAR_IMPORT_ENABLED=true.
    schedule.job(crate::jobs::ImportTjspCalendar).daily_at("05:00");
}

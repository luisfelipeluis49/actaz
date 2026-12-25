mod contact_match_keys;
mod firms;
mod inspire;
mod receipt_deletions;
mod sealed_keys;
mod two_factor;
pub mod vault;
mod whatsapp_phone_hashes;

use laravel::config::Section;
use laravel::schedule::{self, Schedule};

use crate::config::services::{Djen, FederalLegislation, LegalAuthorities};
use crate::jobs::{ImportPublications, is_import_hour};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.command("inspire").hourly();
    schedule
        .command("vault:sweep-orphans")
        .daily_at("03:00")
        .on_one_runner();
    // Court calendar (#25, #102): TJSP suggestions importer + yearly next-year coverage check (Mondays in Q4/Jan).
    schedule
        .job(crate::jobs::ImportTjspCalendar)
        .name("court_calendar.tjsp_import")
        .daily_at("05:00")
        .on_one_runner();
    schedule
        .job(crate::jobs::CheckCourtCalendarCoverage)
        .name("court_calendar.coverage_check")
        .cron("0 11 * 1,10,11,12 MON")
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::hours(1));
    schedule_publications(schedule);
    schedule_retention_and_alerts(schedule);
    schedule_finance_and_portal(schedule);
    schedule_notifications(schedule);
    schedule_agent_runs(schedule);
}

fn schedule_publications(schedule: &mut Schedule) {
    // Publications (#27): 06:15 and 07:15 UTC, gated to 03:15 in São Paulo and to the DJEN_IMPORT_ENABLED flag.
    schedule
        .job(ImportPublications::default())
        .name("publications.import")
        .twice_daily_at(6, 7, 15)
        .when(publication_import_due)
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::hours(3));

    // Stagnation alerts (#31): 09:00 UTC is 06:00 in São Paulo, after the night's publication import.
    schedule
        .job(crate::jobs::DetectStagnation)
        .name("stagnation.detect")
        .daily_at("09:00")
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::hours(1));
    // Publication operations (#89, #90): the jobs return early unless their DJEN_* flags are on.
    // 10:30 UTC = 07:30 in São Paulo, after the morning batches.
    schedule
        .job(crate::jobs::CheckTribunalFreshness::default())
        .name("publications.tribunal_freshness")
        .daily_at("10:30")
        .on_one_runner();
    // 11:30 UTC = 08:30 in São Paulo: the previous business day's cadernos, after the 03:15 targeted import.
    schedule
        .job(crate::jobs::ReconcileCadernos::default())
        .name("publications.caderno_reconciliation")
        .daily_at("11:30")
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::hours(3));
    // Party-name & custom-term watchlists (#217): 07:30 UTC = 04:30 in São Paulo, gated on DJEN_WATCHLIST_ENABLED.
    schedule
        .job(crate::jobs::ImportPublicationWatchlists::default())
        .name("publications.watchlist.import")
        .daily_at("07:30")
        .when(publication_watchlist_enabled)
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::hours(3));
}

fn schedule_retention_and_alerts(schedule: &mut Schedule) {
    schedule
        .job(crate::jobs::ApplyCrmRetention)
        .name("crm.retention.apply")
        .daily_at("06:30")
        .on_one_runner();
    // Retention (#105, ADR 0019): 08:00 UTC = 05:00 in São Paulo. Idempotent; logs counts only.
    schedule
        .job(crate::jobs::ApplyRetention)
        .name("retention.apply")
        .daily_at("08:00")
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::hours(1));
    // Domicílio Judicial Eletrônico (#82): 10:00 UTC = 07:00 in São Paulo, then 16:00 UTC = 13:00. The job returns early
    // unless DOMICILIO_SYNC_ENABLED=true; it lists metadata only and never opens a communication.
    schedule
        .job(crate::jobs::SyncDomicilio::default())
        .name("domicilio.sync")
        .twice_daily_at(10, 16, 0)
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::hours(2));
    schedule_sweeps(schedule);
}

fn schedule_sweeps(schedule: &mut Schedule) {
    // Follow-ups (#36, ADR 0024): hourly, so a reminder dated today shows within an hour of São Paulo midnight.
    // Idempotent; internal reminders only, nothing is sent to leads.
    schedule
        .job(crate::jobs::SweepFollowUps)
        .name("follow_ups.sweep")
        .hourly()
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::minutes(55));
    // Expiration and obligation alerts (#68, ADR 0067): 11:00 UTC = 08:00 in São Paulo. Idempotent per obligation,
    // occurrence date and lead time; notifications only, nothing is sent outside the app.
    schedule
        .job(crate::jobs::SweepDocumentObligations)
        .name("document_obligations.sweep")
        .daily_at("11:00")
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::hours(1));
    // Process monitoring (#70, ADR 0073): 12:00 UTC = 09:00 in São Paulo. The job returns early unless JUDIT_API_KEY is set;
    // idempotent, rate limited, notifications only.
    schedule
        .job(crate::jobs::SweepProcessMonitors::default())
        .name("process_monitoring.sweep")
        .daily_at("12:00")
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::hours(2));
    schedule_reference_corpora(schedule);
}

fn schedule_reference_corpora(schedule: &mut Schedule) {
    // Legal-authority corpus refresh (#215, ADR 0080): weekly Sunday 06:00 UTC = 03:00 in São Paulo,
    // gated on LEGAL_AUTHORITIES_SYNC_ENABLED=true.
    schedule
        .job(crate::jobs::RefreshLegalAuthorities)
        .name("legal_authorities.refresh")
        .cron("0 6 * * SUN")
        .when(legal_authorities_sync_enabled)
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::hours(2));
    // Federal legislation corpus refresh (#216, ADR 0081): weekly Sunday 06:30 UTC = 03:30 in São Paulo,
    // gated on FEDERAL_LEGISLATION_SYNC_ENABLED=true.
    schedule
        .job(crate::jobs::RefreshFederalLegislation)
        .name("federal_legislation.refresh")
        .cron("30 6 * * SUN")
        .when(federal_legislation_sync_enabled)
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::hours(2));
}

fn schedule_finance_and_portal(schedule: &mut Schedule) {
    schedule
        .job(crate::jobs::SweepCollectionReminders)
        .name("finance.collection_reminders.sweep")
        .hourly()
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::minutes(55));
    schedule
        .job(crate::jobs::DeliverCollectionOutbox::default())
        .name("finance.collection_outbox.deliver")
        .every_minute()
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::minutes(10));
    schedule
        .job(crate::jobs::ProcessPaymentWebhooks)
        .name("payments.webhooks.process")
        .every_minute()
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::minutes(1));
    schedule
        .command("finance:retry-receipt-deletions")
        .daily_at("04:00")
        .on_one_runner();
    schedule
        .job(crate::jobs::SweepClientFundDeadlines)
        .name("finance.client_fund_deadlines.sweep")
        .hourly()
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::minutes(55));
    schedule_portal_and_webhooks(schedule);
}

fn schedule_portal_and_webhooks(schedule: &mut Schedule) {
    schedule
        .job(crate::jobs::SweepPortal)
        .name("portal.sweep")
        .daily_at("07:00")
        .on_one_runner();
    schedule
        .job(crate::jobs::SweepWhatsapp)
        .name("whatsapp.sweep")
        .daily_at("07:15")
        .on_one_runner();
    schedule
        .job(crate::jobs::DeliverOutboundWebhooks)
        .name("webhooks.outbound.deliver")
        .every_minute()
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::minutes(1));
}

fn schedule_notifications(schedule: &mut Schedule) {
    // Mail outbox (#101): every minute, atomic FOR UPDATE SKIP LOCKED claim.
    schedule
        .job(crate::jobs::DeliverMailOutbox::default())
        .name("mail_outbox.deliver")
        .every_minute()
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::minutes(2));
    // Deadline reminders (#101): 10:00 UTC = 07:00 in São Paulo. Idempotent per (deadline, kind, target_date).
    schedule
        .job(crate::jobs::SweepDeadlineReminders)
        .name("notifications.deadlines.sweep")
        .daily_at("10:00")
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::hours(1));
    // Deadlines whose responsible person lost access to the case (#519): hourly, one notice per person and date.
    schedule
        .job(crate::jobs::SweepStrandedDeadlines)
        .name("notifications.stranded_deadlines.sweep")
        .hourly()
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::minutes(55));
    // Hearing and expert-examination reminders (#101): hourly, idempotent.
    schedule
        .job(crate::jobs::SweepHearingReminders)
        .name("notifications.hearings.sweep")
        .hourly()
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::minutes(55));
    // Daily notification digest (#101): 11:00 UTC = 08:00 in São Paulo.
    schedule
        .job(crate::jobs::SendDailyNotificationDigests)
        .name("notifications.daily_digest")
        .daily_at("11:00")
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::hours(1));
    schedule_reports(schedule);
}

fn schedule_reports(schedule: &mut Schedule) {
    // Scheduled management reports (#222): 10:30 UTC = 07:30 in São Paulo.
    schedule
        .job(crate::jobs::SendScheduledReports)
        .name("reports.scheduled.send")
        .daily_at("10:30")
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::minutes(10));
}

fn schedule_agent_runs(schedule: &mut Schedule) {
    // Assistant runs (#393, ADR 0083): every minute, closes the runs whose job died. Idempotent; logs counts only.
    schedule
        .job(crate::jobs::SweepStalledAgentRuns)
        .name("agent_runtime.sweep_stalled")
        .every_minute()
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::minutes(1));
    // Court filing (#436, ADR 0079): every minute, moves stale `submitting` packages to `handoff_required`.
    schedule
        .job(crate::jobs::SweepStalledFilingSubmissions)
        .name("court_filing.sweep_stalled_submitting")
        .every_minute()
        .on_one_runner()
        .without_overlapping_for(laravel::time::ToSpan::minutes(1));
}

async fn publication_import_due(config: Section<Djen>) -> laravel::Result<bool> {
    Ok(config.import_enabled && is_import_hour(laravel::now().timestamp())?)
}

async fn publication_watchlist_enabled(config: Section<Djen>) -> laravel::Result<bool> {
    Ok(config.watchlist_enabled)
}

async fn legal_authorities_sync_enabled(config: Section<LegalAuthorities>) -> laravel::Result<bool> {
    Ok(config.sync_enabled)
}

async fn federal_legislation_sync_enabled(config: Section<FederalLegislation>) -> laravel::Result<bool> {
    Ok(config.sync_enabled)
}

//! The queued jobs of the app. A job that a service dispatches lives with that service, because `services` is a layer
//! below; it is listed here all the same.

mod check_court_calendar_coverage;
mod import_tjsp_calendar;

pub use check_court_calendar_coverage::CheckCourtCalendarCoverage;
pub use import_tjsp_calendar::ImportTjspCalendar;

mod import_publications;

pub use import_publications::{ImportPublications, is_import_hour};

mod import_publication_watchlists;

pub use import_publication_watchlists::ImportPublicationWatchlists;

// Stagnation alerts (#31)
mod detect_stagnation;

pub use detect_stagnation::DetectStagnation;
mod check_tribunal_freshness;

pub use check_tribunal_freshness::CheckTribunalFreshness;

mod reconcile_cadernos;

pub use reconcile_cadernos::ReconcileCadernos;

// Retention and erasure (#105)
mod apply_retention;

pub use apply_retention::ApplyRetention;

// Domicílio Judicial Eletrônico for client companies (#82)
mod sync_domicilio;

pub use sync_domicilio::SyncDomicilio;

// Expiration and obligation alerts (#68)
mod sweep_document_obligations;

pub use sweep_document_obligations::SweepDocumentObligations;

// Public data extraction and monitoring (#70)
mod sweep_process_monitors;

pub use sweep_process_monitors::SweepProcessMonitors;

// Follow-ups (#36)
mod sweep_follow_ups;

pub use sweep_follow_ups::SweepFollowUps;

mod sweep_client_fund_deadlines;

pub use sweep_client_fund_deadlines::SweepClientFundDeadlines;

mod apply_crm_retention;

pub use apply_crm_retention::ApplyCrmRetention;

// Collection reminders (#48, #437)
mod deliver_collection_outbox;
mod sweep_collection_reminders;

pub use deliver_collection_outbox::DeliverCollectionOutbox;
pub use sweep_collection_reminders::SweepCollectionReminders;
mod process_payment_webhooks;

pub use process_payment_webhooks::ProcessPaymentWebhooks;

pub use crate::services::rag::jobs::IndexRagSource;
mod run_agent_session;

pub use run_agent_session::RunAgentSession;
mod sweep_stalled_agent_runs;

pub use sweep_stalled_agent_runs::SweepStalledAgentRuns;

pub use crate::services::rag::jobs::TranscribeVaultDocument;
mod validate_document_requirement;

pub use validate_document_requirement::ValidateDocumentRequirement;
mod sweep_portal;

pub use sweep_portal::SweepPortal;
mod process_whatsapp_webhook;

pub use process_whatsapp_webhook::ProcessWhatsappWebhook;
mod sweep_whatsapp;

pub use sweep_whatsapp::SweepWhatsapp;

pub use crate::services::lgpd_requests::GenerateLgpdExport;
mod deliver_outbound_webhooks;

pub use deliver_outbound_webhooks::DeliverOutboundWebhooks;

// Notifications & durable mail outbox (#101)
mod send_daily_notification_digests;
mod sweep_deadline_reminders;
mod sweep_hearing_reminders;
mod sweep_stranded_deadlines;

pub use crate::services::mail_outbox::DeliverMailOutbox;
pub use send_daily_notification_digests::SendDailyNotificationDigests;
pub use sweep_deadline_reminders::SweepDeadlineReminders;
pub use sweep_hearing_reminders::SweepHearingReminders;
pub use sweep_stranded_deadlines::SweepStrandedDeadlines;

// Scheduled management reports (#222)
mod send_scheduled_reports;

pub use send_scheduled_reports::SendScheduledReports;

// Legal-authority corpus refresh (#215)
mod refresh_legal_authorities;

pub use refresh_legal_authorities::RefreshLegalAuthorities;

// Federal legislation corpus refresh (#216)
mod refresh_federal_legislation;

pub use refresh_federal_legislation::RefreshFederalLegislation;

// Stalled court-filing submission recovery (#436)
mod sweep_stalled_filing_submissions;

pub use sweep_stalled_filing_submissions::SweepStalledFilingSubmissions;

#[cfg(test)]
mod tests {
    use laravel::queue::Job;

    use super::*;

    /// These jobs were first queued under the path of their type, and that name is in every stored payload. It stays
    /// the same wherever the code moves.
    #[test]
    fn names_taken_from_a_path_do_not_follow_the_code() {
        let names = [
            CheckCourtCalendarCoverage::NAME,
            DeliverMailOutbox::NAME,
            DetectStagnation::NAME,
            ImportTjspCalendar::NAME,
            IndexRagSource::NAME,
            RefreshFederalLegislation::NAME,
            RefreshLegalAuthorities::NAME,
            SendDailyNotificationDigests::NAME,
            SendScheduledReports::NAME,
            SweepDeadlineReminders::NAME,
            SweepHearingReminders::NAME,
            TranscribeVaultDocument::NAME,
        ];
        assert_eq!(
            names,
            [
                "app::jobs::check_court_calendar_coverage::CheckCourtCalendarCoverage",
                "app::jobs::deliver_mail_outbox::DeliverMailOutbox",
                "app::jobs::detect_stagnation::DetectStagnation",
                "app::jobs::import_tjsp_calendar::ImportTjspCalendar",
                "app::jobs::index_rag_source::IndexRagSource",
                "app::jobs::refresh_federal_legislation::RefreshFederalLegislation",
                "app::jobs::refresh_legal_authorities::RefreshLegalAuthorities",
                "app::jobs::send_daily_notification_digests::SendDailyNotificationDigests",
                "app::jobs::send_scheduled_reports::SendScheduledReports",
                "app::jobs::sweep_deadline_reminders::SweepDeadlineReminders",
                "app::jobs::sweep_hearing_reminders::SweepHearingReminders",
                "app::jobs::transcribe_vault_document::TranscribeVaultDocument",
            ]
        );
    }
}

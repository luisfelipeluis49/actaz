//! Expiration and obligation alerts (#68, ADR 0067).
//!
//! Dates that matter for documents and contracts: renewals, powers of attorney, certificates, payment and filing
//! obligations. Due dates are civil dates in America/Sao_Paulo. They are NOT procedural deadlines: there is no court
//! calendar and nothing here touches the deadline engine (ADR 0011). No LLM is called anywhere in this module.
//!
//! Recurrence is anchored on the series start (`series_start_on`), so a monthly series that starts on 31 January
//! goes 29 February, 31 March, and never drifts. Alerts fire for one slot at a time (the tightest lead time that
//! still applies), and every slot is claimed once per occurrence in `document_obligation_alerts`.

mod actions;
mod create;
mod dates;
mod rotate;
mod sweep;
mod views;

pub use actions::{Closing, close, reassign, snooze};
pub use create::create;
pub use dates::{
    add_months_clamped, alert_slot, days_between, kind_label, leads_of, occurrence_due_on, parse_lead_days,
};
pub use rotate::rotate_encrypted_fields;
pub use sweep::{SweepReport, sweep};
pub use views::{NewObligation, ObligationView, document_visible_to, view_of, views_for, visible_to};

pub const SUBJECT_TYPE: &str = "DocumentObligation";
pub const NOTIFICATION_KIND: &str = "vencimento.alerta";
/// PostgreSQL advisory lock key reserved for the daily obligation sweep.
pub const SWEEP_LOCK_KEY: i64 = 0x4143_5441_5a00_0068;
pub const MAX_LEAD_DAYS: i64 = 90;
pub const MAX_LEAD_TIMES: usize = 6;
/// Notifications, weeks: one overdue alert per week until the obligation is closed.
const OVERDUE_PERIOD_DAYS: i64 = 7;

// ---------------------------------------------------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------------------------------------------------

/// A field error shown under its input (pt-BR messages from the caller).
pub fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = laravel::validation::InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

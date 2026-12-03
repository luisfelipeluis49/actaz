use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::{Timestamp, civil};

use crate::models::hearing::{CASES_MANAGE_PERMISSION, CASES_VIEW_PERMISSION};
use crate::models::task::has_permission;
use crate::models::{LegalCase, User};

pub const STATUS_OPEN: &str = "open";
pub const STATUS_DISMISSED: &str = "dismissed";
pub const STATUS_RESOLVED: &str = "resolved";
pub const ALERT_STATUSES: [&str; 3] = [STATUS_OPEN, STATUS_DISMISSED, STATUS_RESOLVED];

/// Activity-log actions of this module start with this prefix. They never count as movement of the case
/// (`services::stagnation::last_movements`), or an alert would resolve itself the day after it opened.
pub const ACTIVITY_PREFIX: &str = "stagnation_alert.";
pub const SUBJECT_TYPE: &str = "StagnationAlert";
/// The firm's own threshold (#31). Statutory kinds (#106) are in `services::stall_periods`.
pub const KIND_THRESHOLD: &str = "threshold";

/// An active case with no movement for at least its threshold (#31). Opened and resolved by the daily job
/// (`services::stagnation::sweep`), dismissed by a lawyer. At most one `open` row per case (partial unique
/// index). An alert never changes the case or its deadlines. See `docs/domain/stagnation-alerts.md`.
#[model]
pub struct StagnationAlert {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: i64,
    /// The case's responsible lawyer when the job last looked at it.
    pub responsible_user_id: Option<i64>,
    /// Latest movement of the case (America/Sao_Paulo date) when the alert was opened or last refreshed.
    pub last_movement_on: civil::Date,
    pub days_without_movement: i32,
    pub threshold_days: i32,
    /// One of [`ALERT_STATUSES`].
    #[default]
    pub status: String,
    pub dismissed_by_id: Option<i64>,
    pub dismissed_reason: Option<String>,
    /// Snooze: the case may alert again from this date on, even without movement.
    pub dismissed_until: Option<civil::Date>,
    pub dismissed_at: Option<Timestamp>,
    pub resolved_at: Option<Timestamp>,
    /// [`KIND_THRESHOLD`] (#31) or a statutory kind of #106 (`services::stall_periods`).
    #[default]
    pub kind: String,
    /// The step of the kind that fired (`services::stall_periods`); `None` for [`KIND_THRESHOLD`].
    pub stage: Option<String>,
    /// The statutory date the alert points at (one year of stall, end of suspension, prescription).
    pub legal_date: Option<civil::Date>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl StagnationAlert {
    pub fn is_open(&self) -> bool {
        self.status == STATUS_OPEN
    }

    /// Whether this dismissed alert still keeps a new one from opening: no movement since it was dismissed and
    /// its snooze (if any) has not ended.
    pub fn suppresses(&self, last_movement_on: civil::Date, today: civil::Date) -> bool {
        self.status == STATUS_DISMISSED
            && last_movement_on <= self.last_movement_on
            && self.dismissed_until.is_none_or(|until| today < until)
    }

    /// [`Self::suppresses`] for an alert of the same kind at `stage` (#106): a dismissal only silences its own
    /// stage, so the next step of a statutory period (300 → 365 days, 180 → 90 → 30 days) alerts again.
    pub fn suppresses_stage(&self, stage: Option<&str>, reference_on: civil::Date, today: civil::Date) -> bool {
        self.stage.as_deref() == stage && self.suppresses(reference_on, today)
    }

    /// The firm's alert with this ID if its case is visible to the user (sealed-case helpers, #28), else 404.
    pub async fn find_visible(user_id: i64, firm_id: i64, id: i64) -> laravel::Result<StagnationAlert> {
        StagnationAlert::query()
            .filter(
                StagnationAlert::id.eq(id)
                    & StagnationAlert::firm_id.eq(firm_id)
                    & StagnationAlert::legal_case_id.is_in(LegalCase::visible_ids(user_id, firm_id)),
            )
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))
    }
}

pub struct StagnationAlertPolicy;

#[policy]
impl StagnationAlertPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        has_permission(user.id, firm_id, CASES_VIEW_PERMISSION).await
    }

    pub async fn view(user: &User, alert: &StagnationAlert) -> bool {
        Self::can_view(user, alert).await
    }

    /// `law.cases.manage`, or being the alert's responsible lawyer; both also need `law.cases.view` and must see
    /// the case.
    pub async fn dismiss(user: &User, alert: &StagnationAlert) -> bool {
        Self::can_view(user, alert).await
            && (alert.responsible_user_id == Some(user.id)
                || has_permission(user.id, alert.firm_id, CASES_MANAGE_PERMISSION).await)
    }
}

impl StagnationAlertPolicy {
    async fn can_view(user: &User, alert: &StagnationAlert) -> bool {
        has_permission(user.id, alert.firm_id, CASES_VIEW_PERMISSION).await
            && LegalCase::can_view_id(user.id, alert.firm_id, Some(alert.legal_case_id))
                .await
                .unwrap_or(false)
    }
}

#[factory(StagnationAlert)]
pub struct StagnationAlertFactory;

impl StagnationAlertFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<StagnationAlert> {
        let today = laravel::time::today();
        create!(StagnationAlert {
            firm_id: 1,
            legal_case_id: 1,
            last_movement_on: today,
            days_without_movement: 60,
            threshold_days: 60,
        })
    }
}

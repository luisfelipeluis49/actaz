use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model, update};
use laravel::time::{Dates, Timestamp, ToSpan, civil};
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::models::{FirmUser, LegalCase, User, record_activity};
use crate::support::deadlines::{
    self, Calculation, CourtRef, DeadlineError, DeadlineKind, DeadlineRequest, DoubledReason, LengthUnit,
    NationalCalendar, NonWorkingDays, TriggerKind,
};

#[model]
pub struct Deadline {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: i64,
    pub assignee_id: Option<i64>,
    pub kind: String,
    pub title: String,
    pub availability_date: Option<civil::Date>,
    pub publication_date: Option<civil::Date>,
    pub soft_deadline: civil::Date,
    pub fatal_deadline: civil::Date,
    pub completed_at: Option<Timestamp>,
    pub trigger_kind: Option<TriggerKind>,
    pub trigger_date: Option<civil::Date>,
    pub length: Option<i32>,
    pub unit: Option<LengthUnit>,
    pub doubled_reason: Option<DoubledReason>,
    pub court_ref: Option<String>,
    /// Calculation trail, warnings and `rule_version` exactly as computed when the deadline was created.
    pub calculation: Option<serde_json::Value>,
    #[default]
    pub soft_offset_days: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct DeadlinePolicy;

#[policy]
impl DeadlinePolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, "law.cases.view")
            .await
            .unwrap_or(false)
    }

    pub async fn view(user: &User, deadline: &Deadline) -> bool {
        FirmUser::user_has_permission(user.id, deadline.firm_id, "law.cases.view")
            .await
            .unwrap_or(false)
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, "law.cases.manage")
            .await
            .unwrap_or(false)
    }

    pub async fn complete(user: &User, deadline: &Deadline) -> bool {
        FirmUser::user_has_permission(user.id, deadline.firm_id, "law.cases.manage")
            .await
            .unwrap_or(false)
    }
}

/// Inputs for a computed deadline; the caller has already checked that the case and assignee belong to the firm.
pub struct NewDeadline {
    pub title: String,
    pub assignee_id: Option<i64>,
    pub request: DeadlineRequest,
}

/// Calendar used for every computed deadline. TODO(#25): replace with the database-backed per-court calendar.
pub fn court_calendar() -> impl NonWorkingDays {
    NationalCalendar
}

/// Court for a deadline: the explicit `J.TR` reference, or the one embedded in the case's CNJ number
/// (read through `LegalCase::text`, since a sealed case's number is encrypted, #28).
pub fn court_for(explicit: Option<&str>, legal_case: &LegalCase) -> CourtRef {
    explicit
        .and_then(CourtRef::parse)
        .or_else(|| legal_case.text().case_number.as_deref().and_then(CourtRef::parse))
        .unwrap_or_default()
}

/// Runs the engine and turns rule violations into pt-BR validation errors on the matching form field.
pub fn calculate_or_invalid(request: &DeadlineRequest) -> laravel::Result<Calculation> {
    deadlines::calculate(request, &court_calendar()).map_err(|error| {
        let field = match error {
            DeadlineError::ProceduralRequiresBusinessDays | DeadlineError::SubstantiveRequiresCalendarUnit => "unit",
            DeadlineError::DoublingRequiresProcedural => "doubled_reason",
            DeadlineError::InvalidLength => "length",
            DeadlineError::DateOutOfRange => "trigger_date",
        };
        let mut errors = InvalidInput::new();
        errors.add(field, error.to_string());
        errors.into()
    })
}

/// Computes a deadline with the engine and stores it with its calculation trail, logging to `activity_log`.
pub async fn create_deadline_for_case(
    legal_case: &LegalCase,
    actor: &User,
    new: NewDeadline,
) -> laravel::Result<Deadline> {
    let calculation = calculate_or_invalid(&new.request)?;
    let request = &new.request;
    let availability_date = (request.trigger_kind == TriggerKind::Availability).then_some(request.trigger_date);
    let stored_calculation = serde_json::to_value(&calculation)?;

    let deadline = create!(Deadline {
        firm_id: legal_case.firm_id,
        legal_case_id: legal_case.id,
        assignee_id: new.assignee_id,
        kind: kind_name(request.kind),
        title: new.title,
        availability_date: availability_date,
        publication_date: calculation.publication_date,
        soft_deadline: calculation.soft_date,
        fatal_deadline: calculation.fatal_date,
        trigger_kind: Some(request.trigger_kind),
        trigger_date: Some(request.trigger_date),
        length: Some(i32::try_from(request.length).unwrap_or(i32::MAX)),
        unit: Some(request.unit),
        doubled_reason: request.doubled_reason,
        court_ref: request.court.code(),
        calculation: Some(stored_calculation),
        soft_offset_days: i32::try_from(request.soft_offset_days).unwrap_or(0),
    })
    .await?;

    record_activity(
        Some(deadline.firm_id),
        Some(actor.id),
        "deadline.created",
        Some("deadline"),
        Some(deadline.id),
        json!({
            "legal_case_id": deadline.legal_case_id,
            "fatal_deadline": deadline.fatal_deadline,
            "soft_deadline": deadline.soft_deadline,
            "rule_version": calculation.rule_version,
        }),
    )
    .await?;

    Ok(deadline)
}

impl Deadline {
    pub async fn mark_completed(mut self, actor: &User) -> laravel::Result<Deadline> {
        if self.completed_at.is_some() {
            return Ok(self);
        }

        update!(self {
            completed_at: Some(laravel::now().timestamp()),
        })
        .await?;

        record_activity(
            Some(self.firm_id),
            Some(actor.id),
            "deadline.completed",
            Some("deadline"),
            Some(self.id),
            json!({ "legal_case_id": self.legal_case_id }),
        )
        .await?;

        Ok(self)
    }
}

fn kind_name(kind: DeadlineKind) -> &'static str {
    match kind {
        DeadlineKind::Procedural => "procedural",
        DeadlineKind::Substantive => "substantive",
    }
}

#[factory(Deadline)]
pub struct DeadlineFactory;

impl DeadlineFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Deadline> {
        let today = laravel::time::today();
        create!(Deadline {
            firm_id: 1,
            legal_case_id: 1,
            kind: "procedural",
            title: format!("Prazo {}", fake.word()),
            soft_deadline: today.plus(5.days()),
            fatal_deadline: today.plus(10.days()),
        })
    }
}

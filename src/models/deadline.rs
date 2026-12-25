use laravel::auth::policy;
use laravel::db::{self, Condition};
use laravel::model::{Faker, IntoCreate, create, factory, model, update};
use laravel::time::{Dates, Timestamp, ToSpan, civil};
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::models::deadline_change::{DeadlineChange, DeadlineChangeKind};
use crate::models::deadline_workflow::{DOUBLE_CHECK_PERMISSION, WorkflowStatus};
use crate::models::{FirmUser, LegalCase, User, record_activity};
use crate::support::deadlines::{
    AlternateTrigger, Calculation, CourtCalendar, CourtRef, DeadlineError, DeadlineKind, DeadlineRequest,
    DoubledReason, HandBasis, LengthUnit, RecessRule, SubstantiveNature, TriggerKind, Warning,
};

#[model]
pub struct Deadline {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: i64,
    pub assignee_id: Option<i64>,
    /// Work workflow (#29). Read through [`Deadline::workflow`], which resolves NULL for older/factory rows.
    pub workflow_status: Option<WorkflowStatus>,
    pub kind: String,
    pub title: String,
    pub availability_date: Option<civil::Date>,
    pub publication_date: Option<civil::Date>,
    pub soft_deadline: civil::Date,
    pub fatal_deadline: civil::Date,
    pub completed_at: Option<Timestamp>,
    /// Set only by a lawyer's decision on a publication review (#91). Open means `completed_at` and `cancelled_at`
    /// are both null.
    pub cancelled_at: Option<Timestamp>,
    pub cancelled_by_id: Option<i64>,
    pub cancellation_reason: Option<String>,
    pub trigger_kind: Option<TriggerKind>,
    pub trigger_date: Option<civil::Date>,
    pub length: Option<i32>,
    pub unit: Option<LengthUnit>,
    pub doubled_reason: Option<DoubledReason>,
    /// Substantive deadlines only (#98). NULL on procedural deadlines and on substantive ones stored before rule
    /// version `2026-12-03.6`, which the engine reads as judicial.
    pub substantive_nature: Option<SubstantiveNature>,
    pub court_ref: Option<String>,
    /// The portal intimation of the same act (#103, F3). Both NULL on single-trigger deadlines.
    pub alternate_trigger_kind: Option<TriggerKind>,
    pub alternate_trigger_date: Option<civil::Date>,
    /// Criminal deadlines only (#519): the answer about CPP Art. 798-A.
    pub recess_rule: Option<RecessRule>,
    /// Why the fatal date was set by hand (#519); `None` while it is the one the engine counted. A calendar change
    /// proposes nothing for a date set by hand.
    pub hand_basis: Option<HandBasis>,
    /// Calculation trail, warnings and `rule_version` exactly as computed when the deadline was created.
    pub calculation: Option<serde_json::Value>,
    #[default]
    pub soft_offset_days: i32,
    #[default]
    pub portal_visible: bool,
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

    /// Assigning, starting and filing in the work workflow (#29).
    pub async fn work(user: &User, deadline: &Deadline) -> bool {
        FirmUser::user_has_permission(user.id, deadline.firm_id, "law.cases.manage")
            .await
            .unwrap_or(false)
    }

    /// Correcting, setting the date by hand and cancelling (#519): whoever may create a deadline of the case.
    pub async fn change(user: &User, deadline: &Deadline) -> bool {
        Self::work(user, deadline).await
    }

    /// Completing a deadline: since #29 that is the double-check (kept under its #24 name for other modules).
    pub async fn complete(user: &User, deadline: &Deadline) -> bool {
        Self::double_check(user, deadline).await
    }

    /// Reviewing a filing (approve or return). Segregation (never the filer) is enforced by the workflow (#29).
    pub async fn double_check(user: &User, deadline: &Deadline) -> bool {
        FirmUser::user_has_permission(user.id, deadline.firm_id, DOUBLE_CHECK_PERMISSION)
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

/// Calendar used for every computed deadline: national days from code plus the court's calendar entries (#25),
/// loaded for the firm from the trigger date on. Call [`CourtCalendar::calculate`] on the result.
pub async fn court_calendar(firm_id: i64, court: &CourtRef, from: civil::Date) -> laravel::Result<CourtCalendar> {
    crate::models::calendar_entry::court_calendar(firm_id, court, from).await
}

/// The calendar a request needs, loaded from [`DeadlineRequest::calendar_from`]: earlier than the trigger for a
/// backward deadline (#103, F4) or an earlier portal trigger (#103, F3). Use it for every calculation.
pub async fn calendar_for(firm_id: i64, request: &DeadlineRequest) -> laravel::Result<CourtCalendar> {
    court_calendar(firm_id, &request.court, request.calendar_from()).await
}

/// Rebuilds the engine request from a stored deadline, or `None` for rows created before the engine (#24).
pub fn request_for(deadline: &Deadline) -> Option<DeadlineRequest> {
    Some(DeadlineRequest {
        kind: kind_of(deadline)?,
        trigger_kind: deadline.trigger_kind?,
        trigger_date: deadline.trigger_date?,
        length: u32::try_from(deadline.length?).ok()?,
        unit: deadline.unit?,
        doubled_reason: deadline.doubled_reason,
        // NULL for rows stored before rule version 2026-12-03.6: the engine reads it as judicial (#98).
        substantive_nature: deadline.substantive_nature,
        court: deadline
            .court_ref
            .as_deref()
            .and_then(CourtRef::parse)
            .unwrap_or_default(),
        soft_offset_days: u32::try_from(deadline.soft_offset_days).unwrap_or(0),
        alternate_trigger: match (deadline.alternate_trigger_kind, deadline.alternate_trigger_date) {
            (Some(kind), Some(date)) => Some(AlternateTrigger { kind, date }),
            _ => None,
        },
        recess: deadline.recess_rule,
    })
}

/// Runs the engine and turns rule violations into pt-BR validation errors on the matching form field.
pub async fn calculate_or_invalid(firm_id: i64, request: &DeadlineRequest) -> laravel::Result<Calculation> {
    let calendar = Box::pin(calendar_for(firm_id, request)).await?;
    calendar.calculate(request).map_err(|error| {
        let field = match error {
            DeadlineError::ProceduralRequiresBusinessDays
            | DeadlineError::CriminalRequiresCalendarDays
            | DeadlineError::SubstantiveRequiresCalendarUnit => "unit",
            DeadlineError::DoublingRequiresProcedural | DeadlineError::CriminalDoubling => "doubled_reason",
            DeadlineError::InvalidAlternateTrigger => "alternate_trigger_kind",
            DeadlineError::InvalidBackwardDeadline | DeadlineError::CriminalElectronicCitation => "trigger_kind",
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
    create_deadline_for_case_by(legal_case, Some(actor.id), new).await
}

/// [`create_deadline_for_case`] for background jobs with no user (`actor_id = None`), such as the Domicílio's tacit
/// ciência (#82). Same engine, same calendar, same log row (with a `NULL` user).
pub async fn create_deadline_for_case_by(
    legal_case: &LegalCase,
    actor_id: Option<i64>,
    new: NewDeadline,
) -> laravel::Result<Deadline> {
    let mut calculation = Box::pin(calculate_or_invalid(legal_case.firm_id, &new.request)).await?;
    warn_kind_against_area(&mut calculation, new.request.kind, legal_case);
    let deadline = insert_calculated_deadline(legal_case, new, &calculation).await?;

    Box::pin(record_activity(
        Some(deadline.firm_id),
        actor_id,
        "deadline.created",
        Some("deadline"),
        Some(deadline.id),
        json!({
            "legal_case_id": deadline.legal_case_id,
            "fatal_deadline": deadline.fatal_deadline,
            "soft_deadline": deadline.soft_deadline,
            "workflow_status": deadline.workflow().as_str(),
            "rule_version": calculation.rule_version,
            "calendar_entries": calculation.calendar_entries,
        }),
    ))
    .await?;

    Ok(deadline)
}

/// Stores the new deadline row with the dates and calculation the engine produced for its request.
async fn insert_calculated_deadline(
    legal_case: &LegalCase,
    new: NewDeadline,
    calculation: &Calculation,
) -> laravel::Result<Deadline> {
    let request = &new.request;
    let availability_date = (request.trigger_kind == TriggerKind::Availability).then_some(request.trigger_date);
    let stored_calculation = serde_json::to_value(calculation)?;

    let deadline = Box::pin(std::future::IntoFuture::into_future(create!(Deadline {
        firm_id: legal_case.firm_id,
        legal_case_id: legal_case.id,
        assignee_id: new.assignee_id,
        workflow_status: Some(WorkflowStatus::initial(new.assignee_id)),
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
        substantive_nature: (request.kind == DeadlineKind::Substantive)
            .then(|| request.substantive_nature.unwrap_or_default()),
        court_ref: request.court.code(),
        alternate_trigger_kind: request.alternate_trigger.map(|a| a.kind),
        alternate_trigger_date: request.alternate_trigger.map(|a| a.date),
        recess_rule: request.recess_answer(),
        calculation: Some(stored_calculation),
        soft_offset_days: i32::try_from(request.soft_offset_days).unwrap_or(0),
    })))
    .await?;
    Ok(deadline)
}

/// What a portal date did to the deadline of the same act.
pub enum PortalDate {
    /// Counted again with both channels: the earlier fatal date is adopted, so it stays or moves earlier.
    Applied(Deadline),
    /// Set by hand or already filed (#519): its dates stay as they are and a person must check them. With the fatal
    /// date the engine gives for both channels, when it can count.
    Kept(Deadline, Option<civil::Date>),
    /// Closed, with a portal date already, from before the engine, or the engine refuses the pair (the primary trigger
    /// is not a gazette one). Nothing changed.
    NotApplicable,
}

/// Adds the portal intimation of the same act to an open DJEN deadline (#103 F3, filled by the Domicílio, #82). It reads
/// the deadline again under a lock, so a deadline filed, cancelled or dated by someone else meanwhile is not moved.
pub async fn add_alternate_trigger(
    seen: &Deadline,
    alternate: AlternateTrigger,
    actor_id: Option<i64>,
) -> laravel::Result<PortalDate> {
    db::transaction(async |_| {
        let deadline = Deadline::locked(seen.firm_id, seen.id).await?;
        if deadline.completed_at.is_some() || deadline.cancelled_at.is_some() {
            return Ok(PortalDate::NotApplicable);
        }
        let calculation = alternate_recalculation(&deadline, alternate).await?;
        if deadline.hand_basis.is_some() || deadline.change_refusal().is_some() {
            let counted = calculation.map(|counted| counted.fatal_date);
            let deadline = keep_portal_fact(deadline, alternate, counted.is_some(), actor_id).await?;
            return Ok(PortalDate::Kept(deadline, counted));
        }
        match calculation {
            Some(calculation) => apply_alternate_trigger(deadline, alternate, &calculation, actor_id)
                .await
                .map(PortalDate::Applied),
            None => Ok(PortalDate::NotApplicable),
        }
    })
    .await
}

async fn apply_alternate_trigger(
    mut deadline: Deadline,
    alternate: AlternateTrigger,
    calculation: &Calculation,
    actor_id: Option<i64>,
) -> laravel::Result<Deadline> {
    let before = deadline.clone();
    update!(deadline {
        fatal_deadline: calculation.fatal_date,
        soft_deadline: calculation.soft_date,
        publication_date: calculation.publication_date.or(deadline.publication_date),
        alternate_trigger_kind: Some(alternate.kind),
        alternate_trigger_date: Some(alternate.date),
        calculation: Some(serde_json::to_value(calculation)?),
    })
    .await?;
    DeadlineChange::record(DeadlineChangeKind::PortalAdded, &before, &deadline, actor_id, None).await?;

    record_activity(
        Some(deadline.firm_id),
        actor_id,
        "deadline.alternate_trigger_added",
        Some("deadline"),
        Some(deadline.id),
        json!({
            "legal_case_id": deadline.legal_case_id,
            "previous_fatal_deadline": before.fatal_deadline,
            "fatal_deadline": deadline.fatal_deadline,
            "rule_version": calculation.rule_version,
        }),
    )
    .await?;

    Ok(deadline)
}

/// Stores the portal date as a fact, without a change of the dates in force: whoever counts this deadline again later
/// counts both channels. A pair the engine refuses is not stored, or no later count would work.
async fn keep_portal_fact(
    mut deadline: Deadline,
    alternate: AlternateTrigger,
    countable: bool,
    actor_id: Option<i64>,
) -> laravel::Result<Deadline> {
    if countable {
        let before = deadline.clone();
        update!(deadline {
            alternate_trigger_kind: Some(alternate.kind),
            alternate_trigger_date: Some(alternate.date),
        })
        .await?;
        DeadlineChange::record(DeadlineChangeKind::PortalAdded, &before, &deadline, actor_id, None).await?;
    }
    record_activity(
        Some(deadline.firm_id),
        actor_id,
        "deadline.alternate_trigger_kept_out",
        Some("deadline"),
        Some(deadline.id),
        json!({ "legal_case_id": deadline.legal_case_id, "fatal_deadline": deadline.fatal_deadline }),
    )
    .await?;
    Ok(deadline)
}

/// The engine's calculation with the portal trigger added; `None` when there is a portal date already or the engine
/// refuses the pair.
async fn alternate_recalculation(
    deadline: &Deadline,
    alternate: AlternateTrigger,
) -> laravel::Result<Option<Calculation>> {
    if deadline.alternate_trigger_kind.is_some() {
        return Ok(None);
    }
    let Some(mut request) = request_for(deadline) else {
        return Ok(None);
    };
    request.alternate_trigger = Some(alternate);
    let calendar = calendar_for(deadline.firm_id, &request).await?;
    Ok(calendar.calculate(&request).ok())
}

impl Deadline {
    /// The firm's deadline, locked until the transaction ends, so that two people never change it at once.
    pub async fn locked(firm_id: i64, id: i64) -> laravel::Result<Deadline> {
        Deadline::query()
            .filter(Deadline::id.eq(id) & Deadline::firm_id.eq(firm_id))
            .lock_for_update()
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))
    }

    /// Filed and waiting for the double check: what someone wants to decide about its dates waits too (#519).
    pub fn awaits_double_check(&self) -> bool {
        self.cancelled_at.is_none() && self.workflow() == WorkflowStatus::Filed
    }

    /// Why the dates may not change any more (#519), or `None` while they may: only work that is not filed yet.
    pub fn change_refusal(&self) -> Option<&'static str> {
        if self.cancelled_at.is_some() {
            return Some("O prazo foi cancelado e não pode mais ser alterado.");
        }
        match self.workflow() {
            WorkflowStatus::Completed => Some("O prazo já foi cumprido e não pode mais ser alterado."),
            WorkflowStatus::Filed => Some(
                "O prazo já foi protocolado e não pode mais ser alterado. Se o protocolo estiver errado, devolva-o para \
                 correção na conferência.",
            ),
            WorkflowStatus::Triage | WorkflowStatus::Assigned | WorkflowStatus::InProgress => None,
        }
    }

    /// The firm's open deadlines on cases this user may see (sealed cases, #28): the Prazos page and Início (#392).
    pub fn open_visible_to(user_id: i64, firm_id: i64) -> Condition {
        Deadline::firm_id.eq(firm_id)
            & Deadline::completed_at.is_null()
            & Deadline::cancelled_at.is_null()
            & Deadline::legal_case_id.is_in(LegalCase::visible_ids(user_id, firm_id))
    }

    /// Marks the deadline cumprido and logs `deadline.completed` (#24). Since #29 only the double-check
    /// (`deadline_workflow::approve`) calls it from the UI; kept for other modules and tests.
    pub async fn mark_completed(mut self, actor: &User) -> laravel::Result<Deadline> {
        // A cancelled deadline (#91) is closed and never becomes cumprido.
        if self.completed_at.is_some() || self.cancelled_at.is_some() {
            return Ok(self);
        }

        update!(self {
            completed_at: Some(laravel::now().timestamp()),
            workflow_status: Some(WorkflowStatus::Completed),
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

pub fn kind_name(kind: DeadlineKind) -> &'static str {
    match kind {
        DeadlineKind::Procedural => "procedural",
        DeadlineKind::Criminal => "criminal",
        DeadlineKind::Substantive => "substantive",
    }
}

/// The stored kind, or `None` for a row from before the engine (#24).
pub fn kind_of(deadline: &Deadline) -> Option<DeadlineKind> {
    [
        DeadlineKind::Procedural,
        DeadlineKind::Criminal,
        DeadlineKind::Substantive,
    ]
    .into_iter()
    .find(|kind| kind_name(*kind) == deadline.kind)
}

/// Says when the kind of count does not fit the area of the case (#519). A civil count in a criminal case gives a date
/// that is too late, so this warning is in the preview and in the stored calculation.
pub fn warn_kind_against_area(calculation: &mut Calculation, kind: DeadlineKind, legal_case: &LegalCase) {
    let message = match (legal_case.is_criminal(), kind) {
        (true, DeadlineKind::Procedural) => {
            "Este processo é da área penal, e o prazo está contado em dias úteis, pela regra do CPC. O prazo processual \
             penal corre em dias corridos (Art. 798 CPP) e vence antes. Confira o tipo de prazo."
        }
        (true, DeadlineKind::Substantive) => {
            "Este processo é da área penal. Prazos de direito penal, como a decadência do direito de queixa, incluem o \
             dia do começo (Art. 10 CP), e esta contagem o exclui: a data certa pode ser anterior."
        }
        (false, DeadlineKind::Criminal) if legal_case.practice_area.is_some() => {
            "Este processo não é da área penal, e o prazo está contado em dias corridos, pela regra do CPP. No processo \
             civil os prazos correm em dias úteis (Art. 219 CPC). Confira o tipo de prazo."
        }
        _ => return,
    };
    calculation.warnings.push(Warning {
        code: "kind_against_area".to_string(),
        message: message.to_string(),
    });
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

//! Applies [`evaluation::decide`](super::evaluation::decide) to a stored communication: creates the deadline through
//! the normal path (`models::deadline`), raises the J4 alert, or waits. Shared by the listing job, the opening
//! (J3) and linking a case.
//!
//! Nothing here logs or alerts with case text: activity metadata holds ids, dates and codes only (sealed cases, #28).

use laravel::db;
use laravel::model::update;
use laravel::time::ToSpan;
use laravel::time::civil::Date;
use serde_json::json;

use super::counting::{court_of, deadline_request, length_of, linked_case, title_of};
use super::evaluation::{Decision, Facts, decide};
use super::pairing::{open_deadline_of, paired_publication};
use crate::models::court::time_zone_for;
use crate::models::deadline::{NewDeadline, calendar_for, court_calendar, create_deadline_for_case_by};
use crate::models::deadline_acts::Act;
use crate::models::deadline_portal::{PortalDate, add_alternate_trigger};
use crate::models::domicilio::{
    ALERT_CITATION_NOT_CONFIRMED, ALERT_DEADLINE_FAILED, ALERT_NEEDS_CASE, DomicilioClient, DomicilioCommunication,
    DomicilioOpening, OPENING_ALREADY_OPENED, OPENING_OPENED, OUTCOME_CANCELLED, OUTCOME_CITATION_NOT_CONFIRMED,
    OUTCOME_DEADLINE, OUTCOME_DEADLINE_FAILED, OUTCOME_PENDING, STATUS_AWARE, STATUS_CONTENT_OBTAINED,
    SUBJECT_COMMUNICATION,
};
use crate::models::{Deadline, LegalCase, Publication, record_activity};
use crate::services::deadline_assignees::can_take;
use crate::services::notifications::events::{notify_needs_assignee, notify_portal_date_kept};
use crate::services::publications::moved_deadlines::{link_deadline, tell_left_behind};
use crate::support::deadlines::{AlternateTrigger, CourtRef, TriggerKind};

/// What happened to one communication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Applied {
    Unchanged,
    Waiting,
    Cancelled,
    DeadlineCreated(i64),
    /// The DJEN deadline of the same act got the portal date (#103 F3).
    DeadlineUpdated(i64),
    /// The deadline of the same act keeps its date: it was set by hand or is already filed (#519).
    DeadlineKept(i64),
    CitationNotConfirmed,
    NeedsCase,
    DeadlineFailed,
}

/// Evaluates one pending communication on `today` (court-local) and applies the decision, all of it or nothing. The row
/// is read again under its lock: the listing job, an opening and a link may work on it at the same time.
pub async fn apply(
    client: &DomicilioClient,
    seen: &DomicilioCommunication,
    actor_id: Option<i64>,
) -> laravel::Result<Applied> {
    db::transaction(async |_| {
        let communication = locked(seen.firm_id, seen.id).await?;
        if communication.outcome != OUTCOME_PENDING {
            return Ok(Applied::Unchanged);
        }
        Box::pin(settle(client, communication, actor_id)).await
    })
    .await
}

/// The firm's communication, locked until the transaction ends.
pub async fn locked(firm_id: i64, id: i64) -> laravel::Result<DomicilioCommunication> {
    DomicilioCommunication::query()
        .filter(DomicilioCommunication::id.eq(id) & DomicilioCommunication::firm_id.eq(firm_id))
        .lock_for_update()
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// Ciência is registered at the court, but [`apply`] failed and left nothing behind. The alert puts the communication in
/// front of a person; it stays pending, so the next listing and a new link try again.
pub async fn deadline_missing(communication: &DomicilioCommunication, actor_id: i64) -> laravel::Result<Applied> {
    db::transaction(async |_| {
        let mut communication = locked(communication.firm_id, communication.id).await?;
        if communication.outcome != OUTCOME_PENDING {
            return Ok(Applied::Unchanged);
        }
        update!(communication {
            alert_kind: Some(ALERT_DEADLINE_FAILED.to_string()),
            alert_raised_at: Some(laravel::now().timestamp()),
        })
        .await?;
        let metadata = json!({ "retry": true });
        log(&communication, Some(actor_id), "domicilio.deadline_failed", metadata).await?;
        Ok(Applied::DeadlineFailed)
    })
    .await
}

async fn settle(
    client: &DomicilioClient,
    mut communication: DomicilioCommunication,
    actor_id: Option<i64>,
) -> laravel::Result<Applied> {
    let legal_case = linked_case(&communication).await?;
    let court = court_of(&communication, legal_case.as_ref()).await?;
    let zone = time_zone_for(&court).await?;
    let from = communication
        .sent_on
        .checked_sub(7.days())
        .unwrap_or(communication.sent_on);
    let calendar = court_calendar(communication.firm_id, &court, from).await?;
    let today = laravel::now().in_tz(&zone)?.date();
    let facts = facts_for(client, &communication, today).await?;

    match decide(&facts, &calendar, &court) {
        Decision::Wait => Ok(Applied::Waiting),
        Decision::Cancelled => cancel(communication, actor_id).await,
        Decision::CitationNotConfirmed { alert_on, task_due_on } => {
            citation_not_confirmed(&mut communication, alert_on, task_due_on, actor_id).await
        }
        Decision::Deadline { trigger, date } => {
            let portal = AlternateTrigger { kind: trigger, date };
            Box::pin(after_ciencia(communication, legal_case, court, portal, actor_id)).await
        }
    }
}

async fn facts_for(
    client: &DomicilioClient,
    communication: &DomicilioCommunication,
    today: Date,
) -> laravel::Result<Facts> {
    Ok(Facts {
        communication_type: communication.communication_type.clone(),
        public_law: client.is_public_law(),
        portal_status: communication.portal_status.clone(),
        sent_on: communication.sent_on,
        ciencia_due_on: communication.ciencia_due_on,
        aware_on: aware_on(communication).await?,
        today,
    })
}

async fn cancel(mut communication: DomicilioCommunication, actor_id: Option<i64>) -> laravel::Result<Applied> {
    update!(communication {
        outcome: OUTCOME_CANCELLED.to_string()
    })
    .await?;
    log(&communication, actor_id, "domicilio.communication_cancelled", json!({})).await?;
    Ok(Applied::Cancelled)
}

async fn citation_not_confirmed(
    communication: &mut DomicilioCommunication,
    alert_on: Date,
    task_due_on: Date,
    actor_id: Option<i64>,
) -> laravel::Result<Applied> {
    update!(communication {
        outcome: OUTCOME_CITATION_NOT_CONFIRMED.to_string(),
        alert_kind: Some(ALERT_CITATION_NOT_CONFIRMED.to_string()),
        alert_raised_at: Some(laravel::now().timestamp()),
        suggested_task_due_on: Some(task_due_on),
    })
    .await?;
    let metadata = json!({ "alert_on": alert_on, "suggested_task_due_on": task_due_on });
    log(communication, actor_id, "domicilio.citation_not_confirmed", metadata).await?;
    Ok(Applied::CitationNotConfirmed)
}

/// Raises the "needs a case" alert once; later evaluations leave it alone.
async fn needs_case(
    communication: &mut DomicilioCommunication,
    trigger: TriggerKind,
    date: Date,
    actor_id: Option<i64>,
) -> laravel::Result<Applied> {
    if communication.alert_kind.as_deref() == Some(ALERT_NEEDS_CASE) {
        return Ok(Applied::NeedsCase);
    }
    update!(communication {
        alert_kind: Some(ALERT_NEEDS_CASE.to_string()),
        alert_raised_at: Some(laravel::now().timestamp()),
    })
    .await?;
    log(
        communication,
        actor_id,
        "domicilio.needs_case",
        json!({ "trigger": trigger, "date": date }),
    )
    .await?;
    Ok(Applied::NeedsCase)
}

/// Ciência happened: the deadline, or the alert that it needs a case first.
async fn after_ciencia(
    mut communication: DomicilioCommunication,
    legal_case: Option<LegalCase>,
    court: CourtRef,
    portal: AlternateTrigger,
    actor_id: Option<i64>,
) -> laravel::Result<Applied> {
    let Some(legal_case) = legal_case else {
        return needs_case(&mut communication, portal.kind, portal.date, actor_id).await;
    };
    let outcome = settle_deadline(communication, &legal_case, court, portal, actor_id).await?;
    outcome.tell(legal_case).await
}

/// What became of the deadline, and with it whom to tell.
enum Outcome {
    Failed,
    Created(Deadline),
    Updated(Deadline),
    /// With the communication, and the fatal date of both channels when the engine can count.
    Kept(Deadline, i64, Option<Date>),
}

impl Outcome {
    /// The notices go out once everything is stored: one that fails must not undo the deadline.
    async fn tell(self, legal_case: LegalCase) -> laravel::Result<Applied> {
        let applied = match &self {
            Outcome::Failed => return Ok(Applied::DeadlineFailed),
            Outcome::Updated(deadline) => return Ok(Applied::DeadlineUpdated(deadline.id)),
            Outcome::Created(deadline) => Applied::DeadlineCreated(deadline.id),
            Outcome::Kept(deadline, ..) => Applied::DeadlineKept(deadline.id),
        };
        db::after_commit(move || async move {
            self.notify_or_log(&legal_case).await;
            Ok(())
        })
        .await?;
        Ok(applied)
    }

    /// The page of the deadline asks for the decision too, and `SweepStrandedDeadlines` tells again.
    async fn notify_or_log(&self, legal_case: &LegalCase) {
        if let Err(error) = db::transaction(async |_| self.notify(legal_case).await).await {
            tracing::error!(legal_case_id = legal_case.id, %error, "a notice about a Domicílio deadline failed");
        }
    }

    async fn notify(&self, legal_case: &LegalCase) -> laravel::Result<()> {
        match self {
            Outcome::Created(deadline) if deadline.assignee_id.is_none() => {
                notify_needs_assignee(deadline, legal_case).await?;
            }
            Outcome::Kept(deadline, communication_id, counted) => {
                notify_portal_date_kept(deadline, legal_case, *communication_id, *counted).await?;
            }
            _ => {}
        }
        Ok(())
    }
}

/// Creates the deadline of a communication whose ciência was taken (or deemed taken), or adds the portal date to the
/// DJEN deadline of the same act. On an engine refusal the communication keeps a critical alert: ciência happened, so a
/// missing deadline must never go unnoticed.
async fn settle_deadline(
    mut communication: DomicilioCommunication,
    legal_case: &LegalCase,
    court: CourtRef,
    portal: AlternateTrigger,
    actor_id: Option<i64>,
) -> laravel::Result<Outcome> {
    let publication = paired_publication(&communication, legal_case).await?;
    if let Some(publication) = &publication
        && let Some(outcome) = Box::pin(join_paired_deadline(&mut communication, publication, portal, actor_id)).await?
    {
        return Ok(outcome);
    }

    let criminal = legal_case.is_criminal();
    let (length, provisional) = length_of(&communication, criminal);
    let new = NewDeadline {
        title: title_of(&communication, provisional.then_some(length)),
        assignee_id: responsible_for(legal_case).await?,
        request: deadline_request(criminal, court, portal, length, publication.as_ref()),
        acts: acts_behind(&communication, publication.as_ref()),
    };
    let calendar = calendar_for(legal_case.firm_id, &new.request).await?;
    if calendar.calculate(&new.request).is_err() {
        fail_deadline(&mut communication, portal.kind, actor_id).await?;
        return Ok(Outcome::Failed);
    }

    let deadline = Box::pin(create_deadline_for_case_by(legal_case, actor_id, new)).await?;
    if let Some(publication) = &publication {
        link_act(publication, &deadline, actor_id).await?;
    }
    let metadata = json!({ "deadline_id": deadline.id, "trigger": portal.kind, "provisional_length": provisional });
    let action = "domicilio.deadline_created";
    finish_deadline(&mut communication, deadline.id, action, metadata, actor_id).await?;
    Ok(Outcome::Created(deadline))
}

/// Links the new deadline to the publication of the same act. One that went to another case meanwhile leaves it behind,
/// and the responsible person is told once it is stored: a notice that fails must not undo the deadline (#519).
async fn link_act(publication: &Publication, deadline: &Deadline, actor_id: Option<i64>) -> laravel::Result<()> {
    let (_, moved) = link_deadline(publication, deadline, actor_id).await?;
    if !moved {
        return Ok(());
    }
    let (publication_id, left) = (publication.id, deadline.clone());
    db::after_commit(move || async move {
        tell_or_log(publication_id, left, actor_id).await;
        Ok(())
    })
    .await
}

async fn tell_or_log(publication_id: i64, left: Deadline, actor_id: Option<i64>) {
    let left = [left];
    let told = db::transaction(async |_| tell_left_behind(publication_id, &left, actor_id).await).await;
    if let Err(error) = told {
        tracing::error!(publication_id, %error, "a notice about a deadline left behind failed");
    }
}

fn acts_behind(communication: &DomicilioCommunication, publication: Option<&Publication>) -> Vec<Act> {
    let published = publication.map(Act::of_publication);
    published
        .into_iter()
        .chain([Act::of_communication(communication)])
        .collect()
}

/// Gives the portal date to the open deadline of the paired DJEN publication. A date set by hand and a filed deadline
/// stay as they are, and the communication belongs to that deadline all the same: a second one for the same act would
/// be wrong (#519). `None` when the act needs a deadline of its own.
async fn join_paired_deadline(
    communication: &mut DomicilioCommunication,
    publication: &Publication,
    portal: AlternateTrigger,
    actor_id: Option<i64>,
) -> laravel::Result<Option<Outcome>> {
    let Some(existing) = open_deadline_of(publication).await? else {
        return Ok(None);
    };
    let (id, action, outcome) = match Box::pin(add_alternate_trigger(&existing, portal, actor_id)).await? {
        PortalDate::Applied(deadline) => (deadline.id, "domicilio.deadline_updated", Outcome::Updated(deadline)),
        PortalDate::Kept(deadline, counted) => {
            let kept = Outcome::Kept(deadline.clone(), communication.id, counted);
            (deadline.id, "domicilio.deadline_kept", kept)
        }
        PortalDate::NotApplicable => return Ok(None),
    };
    finish_deadline(communication, id, action, json!({ "deadline_id": id }), actor_id).await?;
    Ok(Some(outcome))
}

/// The lawyer of the case, when they can do the work (#519); without one the deadline waits in triage and the firm hears
/// about it.
async fn responsible_for(legal_case: &LegalCase) -> laravel::Result<Option<i64>> {
    match legal_case.responsible_user_id {
        Some(id) if can_take(id, legal_case.firm_id, legal_case.id).await? => Ok(Some(id)),
        _ => Ok(None),
    }
}

async fn fail_deadline(
    communication: &mut DomicilioCommunication,
    trigger: TriggerKind,
    actor_id: Option<i64>,
) -> laravel::Result<()> {
    update!(communication {
        outcome: OUTCOME_DEADLINE_FAILED.to_string(),
        alert_kind: Some(ALERT_DEADLINE_FAILED.to_string()),
        alert_raised_at: Some(laravel::now().timestamp()),
    })
    .await?;
    log(
        communication,
        actor_id,
        "domicilio.deadline_failed",
        json!({ "trigger": trigger }),
    )
    .await
}

/// Marks the communication as having a deadline (keeping only the J4 alert) and logs it.
async fn finish_deadline(
    communication: &mut DomicilioCommunication,
    deadline_id: i64,
    action: &str,
    metadata: serde_json::Value,
    actor_id: Option<i64>,
) -> laravel::Result<()> {
    update!(communication {
        outcome: OUTCOME_DEADLINE.to_string(),
        deadline_id: Some(deadline_id),
        alert_kind: kept_alert(communication),
    })
    .await?;
    log(communication, actor_id, action, metadata).await
}

/// The J4 alert outlives the deadline (the fine risk and the justification task remain), also when the alert about a
/// missing deadline or a missing case took its place. Other alerts are resolved. Only J4 suggests a task.
fn kept_alert(communication: &DomicilioCommunication) -> Option<String> {
    communication
        .suggested_task_due_on
        .map(|_| ALERT_CITATION_NOT_CONFIRMED.to_string())
}

/// The court-local date of the ciência actually taken: an opening in ActaZ, or the portal's `dataCiente` when the
/// company opened it in the portal (`CIENTE`, `INTEIRO_TEOR_OBTIDO`).
async fn aware_on(communication: &DomicilioCommunication) -> laravel::Result<Option<Date>> {
    let opening = DomicilioOpening::query()
        .filter(
            DomicilioOpening::firm_id.eq(communication.firm_id)
                & DomicilioOpening::domicilio_communication_id.eq(communication.id)
                & DomicilioOpening::result.is_in([OPENING_OPENED, OPENING_ALREADY_OPENED]),
        )
        .order_by(DomicilioOpening::id.asc())
        .first()
        .await?;
    let portal = [STATUS_AWARE, STATUS_CONTENT_OBTAINED]
        .contains(&communication.portal_status.as_str())
        .then_some(communication.portal_ciencia_on)
        .flatten();

    Ok(match (opening.map(|o| o.court_local_date), portal) {
        (Some(ours), Some(theirs)) => Some(ours.min(theirs)),
        (ours, theirs) => ours.or(theirs),
    })
}

async fn log(
    communication: &DomicilioCommunication,
    actor_id: Option<i64>,
    action: &str,
    mut metadata: serde_json::Value,
) -> laravel::Result<()> {
    metadata["domicilio_client_id"] = json!(communication.domicilio_client_id);
    metadata["legal_case_id"] = json!(communication.legal_case_id);
    metadata["communication_type"] = json!(communication.communication_type);
    record_activity(
        Some(communication.firm_id),
        actor_id,
        action,
        Some(SUBJECT_COMMUNICATION),
        Some(communication.id),
        metadata,
    )
    .await?;
    Ok(())
}

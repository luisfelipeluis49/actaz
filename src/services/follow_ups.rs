//! Follow-ups (#36, ADR 0024): at most three internal reminders for a lead who asked for service and hasn't replied.
//!
//! CRM legal rules, rule 7 (CED arts. 39–40; Provimento 205/2021 arts. 1º, 3º; EOAB art. 34, IV): at most three
//! operational reminders, at D+2, D+7 and D+15 calendar days from the request; one that falls on a weekend or a
//! national holiday moves to the next business day; none once the lead is lost. In M2 a follow-up only reminds the
//! responsible lawyer, who contacts the lead by hand. Nothing here sends anything to the lead (automatic messages are
//! #101).

use laravel::db::query;
use laravel::time::civil::{Date, Weekday};
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;

use crate::models::follow_up::{
    CANCEL_LOST, CANCEL_MANUAL, CANCEL_REPLIED, CANCEL_WON, STATUS_CANCELLED, STATUS_DUE, SUBJECT_TYPE,
};
use crate::models::{Firm, record_activity};
use crate::support::deadlines::{CourtRef, NationalCalendar, NonWorkingDays, NonWorkingKind};

pub const TIMEZONE: &str = "America/Sao_Paulo";

/// Calendar days from the request to each reminder (rule 7).
pub const OFFSETS: [i64; 3] = [2, 7, 15];

/// The request date in São Paulo, so a lead who writes at 23:30 local time counts from that local day.
pub fn sao_paulo_date(at: Timestamp) -> laravel::Result<Date> {
    Ok(at.in_tz(TIMEZONE)?.date())
}

/// Monday to Friday and not a national holiday (Lei 662/1949 art. 1º; Lei 6.802/1980; Lei 14.759/2023).
///
/// Uses the national calendar only: no court calendars, no Lei 5.010/1966 art. 62 days, no court suspensions, no
/// state or municipal holidays (owner decision on #36). A reminder is an office act, not a court filing.
pub fn is_business_day(date: Date) -> bool {
    if matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday) {
        return false;
    }
    !NationalCalendar
        .non_working_reason(&CourtRef::unknown(), date)
        .is_some_and(|reason| reason.kind == NonWorkingKind::Holiday)
}

/// `date` itself when it is a business day, otherwise the next one.
pub fn on_or_after_business_day(date: Date) -> Date {
    let mut day = date;
    // A week always has a business day; the bound only guards against a broken calendar.
    for _ in 0..14 {
        if is_business_day(day) {
            return day;
        }
        day = day
            .tomorrow()
            .expect("follow-up dates stay far from the calendar's end");
    }
    day
}

/// The three reminder dates for a request made on `requested_on` (rule 7): D+2, D+7 and D+15 calendar days, each
/// moved to the next business day when it falls on a weekend or a national holiday.
pub fn follow_up_dates(requested_on: Date) -> [Date; 3] {
    OFFSETS.map(|days| {
        on_or_after_business_day(
            requested_on
                .checked_add(days.days())
                .expect("follow-up dates stay far from the calendar's end"),
        )
    })
}

/// Creates the three follow-ups of an intake opportunity. Runs in the intake transaction (ADR 0021, ADR 0023).
pub async fn schedule_for_intake(
    firm_id: i64,
    opportunity_id: i64,
    contact_id: i64,
    requested_on: Date,
    actor_user_id: Option<i64>,
) -> laravel::Result<()> {
    for (sequence, due_on) in (1_i16..).zip(follow_up_dates(requested_on)) {
        let id = query!(
            "INSERT INTO follow_ups (firm_id, opportunity_id, contact_id, sequence, due_on)
                SELECT {firm_id}, id, contact_id, {sequence}, {due_on} FROM opportunities
                WHERE firm_id = {firm_id} AND id = {opportunity_id} AND contact_id = {contact_id}
                RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
        record_activity(
            Some(firm_id),
            actor_user_id,
            "follow_up.created",
            Some(SUBJECT_TYPE),
            Some(id),
            json!({ "opportunity_id": opportunity_id, "contact_id": contact_id, "sequence": sequence }),
        )
        .await?;
    }
    Ok(())
}

/// Which open follow-ups to cancel.
#[derive(Clone, Copy, Debug)]
pub enum Scope {
    Opportunity(i64),
    /// Every opportunity of the contact: a reply from the lead answers all of them.
    Contact(i64),
    One(i64),
}

#[derive(laravel::db::FromRow)]
struct Cancelled {
    id: i64,
    opportunity_id: i64,
    contact_id: i64,
    sequence: i16,
}

/// Cancels the pending and due follow-ups in `scope` and logs each one. Callers run it in the transaction of the change
/// that stops the reminders (a reply, a loss, a win), so a cancel never races with the sweep: both update the same rows,
/// and the row lock orders them. `cancelled_by` is set for manual cancellations only.
pub async fn cancel_open(firm_id: i64, scope: Scope, reason: &str, actor_user_id: Option<i64>) -> laravel::Result<u64> {
    let (opportunity_id, contact_id, follow_up_id) = match scope {
        Scope::Opportunity(id) => (Some(id), None, None),
        Scope::Contact(id) => (None, Some(id), None),
        Scope::One(id) => (None, None, Some(id)),
    };
    let cancelled_by = actor_user_id.filter(|_| reason == CANCEL_MANUAL);
    let rows = query!(
        "UPDATE follow_ups
            SET status = {STATUS_CANCELLED}, cancel_reason = {reason}, cancelled_at = now(),
                cancelled_by_id = {cancelled_by}, updated_at = now()
            WHERE firm_id = {firm_id} AND status IN ('pending', 'due')
                AND ({opportunity_id}::bigint IS NULL OR opportunity_id = {opportunity_id})
                AND ({contact_id}::bigint IS NULL OR contact_id = {contact_id})
                AND ({follow_up_id}::bigint IS NULL OR id = {follow_up_id})
            RETURNING id, opportunity_id, contact_id, sequence"
    )
    .select_as::<Cancelled>()
    .await?;
    for row in &rows {
        record_activity(
            Some(firm_id),
            actor_user_id,
            "follow_up.cancelled",
            Some(SUBJECT_TYPE),
            Some(row.id),
            json!({
                "opportunity_id": row.opportunity_id,
                "contact_id": row.contact_id,
                "sequence": row.sequence,
                "reason": reason,
            }),
        )
        .await?;
    }
    Ok(rows.len() as u64)
}

/// What one sweep did, for logs and tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SweepReport {
    pub due: u32,
    pub cancelled: u32,
}

#[derive(laravel::db::FromRow)]
struct MarkedDue {
    id: i64,
    opportunity_id: i64,
    contact_id: i64,
    sequence: i16,
    responsible_member_id: Option<i64>,
}

#[derive(laravel::db::FromRow)]
struct MemberId {
    id: i64,
}

#[derive(laravel::db::FromRow)]
struct Stale {
    id: i64,
    reason: String,
}

/// The hourly job: marks pending follow-ups due on or before today (São Paulo) as due, which puts them on the
/// responsible lawyer's list of pending follow-ups. Idempotent: a second run on the same day changes nothing.
///
/// The listeners cancel follow-ups in the transaction of a reply, a loss or a win. This sweep checks the same facts
/// again before reminding anyone, so a missed event can't remind a lawyer about a lost lead.
pub async fn sweep(now: Timestamp) -> laravel::Result<SweepReport> {
    let mut report = SweepReport::default();
    for firm in Firm::query().order_by(Firm::id.asc()).get().await? {
        sweep_firm(firm.id, now, &mut report).await?;
    }
    Ok(report)
}

/// [`sweep`] for one firm.
pub async fn sweep_firm(firm_id: i64, now: Timestamp, report: &mut SweepReport) -> laravel::Result<()> {
    let today = sao_paulo_date(now)?;

    // Safety net: the same facts the listeners act on. A won or lost opportunity, or an inbound entry from the lead
    // (not a correction; ADR 0022), stops its open follow-ups. Follow-ups are only created in the transaction that
    // creates the contact, so every entry of the contact was logged after them (`contact_interactions` has no
    // creation time, and `occurred_at` is typed by staff and may be backdated).
    let stale = query!(
        "SELECT follow_up.id,
                CASE WHEN opportunity.status = 'lost' THEN {CANCEL_LOST}
                     WHEN opportunity.status = 'won' THEN {CANCEL_WON}
                     ELSE {CANCEL_REPLIED} END AS reason
            FROM follow_ups AS follow_up
            JOIN opportunities AS opportunity
                ON opportunity.firm_id = follow_up.firm_id AND opportunity.id = follow_up.opportunity_id
            WHERE follow_up.firm_id = {firm_id} AND follow_up.status IN ('pending', 'due')
                AND (opportunity.status <> 'open' OR EXISTS (
                    SELECT 1 FROM contact_interactions AS reply
                    WHERE reply.firm_id = follow_up.firm_id AND reply.contact_id = follow_up.contact_id
                        AND reply.direction = 'entrada' AND reply.corrects_interaction_id IS NULL
                ))
            ORDER BY follow_up.id"
    )
    .select_as::<Stale>()
    .await?;
    for row in stale {
        report.cancelled += cancel_open(firm_id, Scope::One(row.id), &row.reason, None).await? as u32;
    }

    // One statement checks the opportunity and the reply guard and moves the row, so a loss committed in between is
    // either seen here or cancels the row after it (the listener cancels due rows too).
    let marked = query!(
        "UPDATE follow_ups AS follow_up
            SET status = {STATUS_DUE}, reminded_at = {now}, updated_at = {now}
            FROM opportunities AS opportunity
            WHERE follow_up.firm_id = {firm_id} AND follow_up.status = 'pending' AND follow_up.due_on <= {today}
                AND opportunity.firm_id = follow_up.firm_id AND opportunity.id = follow_up.opportunity_id
                AND opportunity.status = 'open'
                AND NOT EXISTS (
                    SELECT 1 FROM contact_interactions AS reply
                    WHERE reply.firm_id = follow_up.firm_id AND reply.contact_id = follow_up.contact_id
                        AND reply.direction = 'entrada' AND reply.corrects_interaction_id IS NULL
                )
            RETURNING follow_up.id, follow_up.opportunity_id, follow_up.contact_id, follow_up.sequence,
                follow_up.responsible_member_id"
    )
    .select_as::<MarkedDue>()
    .await?;
    if marked.is_empty() {
        return Ok(());
    }

    // TODO(#40): without a responsible lawyer, the reminder goes to the firm's Administrators.
    let administrators = query!(
        "SELECT member.id FROM firm_user AS member
            JOIN profiles ON profiles.id = member.profile_id
            WHERE member.firm_id = {firm_id} AND member.active AND profiles.name = 'Administrator'
            ORDER BY member.id"
    )
    .select_as::<MemberId>()
    .await?
    .into_iter()
    .map(|member| member.id)
    .collect::<Vec<_>>();
    for row in marked {
        let recipients = match row.responsible_member_id {
            Some(id) => vec![id],
            None => administrators.clone(),
        };
        record_activity(
            Some(firm_id),
            None,
            "follow_up.due",
            Some(SUBJECT_TYPE),
            Some(row.id),
            json!({
                "opportunity_id": row.opportunity_id,
                "contact_id": row.contact_id,
                "sequence": row.sequence,
                "recipient_member_ids": recipients,
            }),
        )
        .await?;
        report.due += 1;
    }
    Ok(())
}

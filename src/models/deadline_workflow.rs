//! The deadline work workflow (#29, ADR 0015, `docs/domain/deadline-workflow.md`).
//!
//! ```text
//! triage ──assign──▶ assigned ──start──▶ in_progress ──file (proof)──▶ filed ──approve (2nd user)──▶ completed
//!                                             ▲                          │
//!                                             └────────return (reason)───┘
//! ```
//!
//! Reassignment is allowed in `triage`, `assigned` and `in_progress` (triage moves to assigned; the others keep
//! their status). `completed_at` is set only when a second user approves the filing (segregation of duties: the
//! reviewer is never the filer, whatever their profile). Every transition is logged with ids only.
//!
//! This module holds the states and what may follow them; `services::deadline_workflow` carries the transitions out.

use laravel::prelude::Enum;
use laravel::time::Timestamp;
use laravel::validation::InvalidInput;
use serde::{Deserialize, Serialize};

use crate::models::{Deadline, FilingProof, LegalCase, User};
use crate::support::deadlines::CourtRef;

pub const FIRM_TIMEZONE: &str = "America/Sao_Paulo";
/// Permission to review a filing and complete the deadline (seeded for Administrator and Autônomo).
pub const DOUBLE_CHECK_PERMISSION: &str = "law.deadlines.double_check";
/// Assigning, starting and filing reuse the case management permission.
pub const MANAGE_PERMISSION: &str = "law.cases.manage";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowStatus {
    /// Created without an assignee (e.g. from a publication); waits for a manager to assign a lawyer.
    Triage,
    Assigned,
    InProgress,
    /// Filed in court with a proof; waits for the double-check.
    Filed,
    /// Double-checked by a second user: the deadline is cumprido and `completed_at` is set.
    Completed,
}

pub const WORKFLOW_STATUSES: [WorkflowStatus; 5] = [
    WorkflowStatus::Triage,
    WorkflowStatus::Assigned,
    WorkflowStatus::InProgress,
    WorkflowStatus::Filed,
    WorkflowStatus::Completed,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkflowAction {
    Assign,
    Start,
    File,
    Approve,
    Return,
}

pub const WORKFLOW_ACTIONS: [WorkflowAction; 5] = [
    WorkflowAction::Assign,
    WorkflowAction::Start,
    WorkflowAction::File,
    WorkflowAction::Approve,
    WorkflowAction::Return,
];

impl WorkflowStatus {
    /// Status a new deadline starts in.
    pub fn initial(assignee_id: Option<i64>) -> WorkflowStatus {
        if assignee_id.is_some() {
            WorkflowStatus::Assigned
        } else {
            WorkflowStatus::Triage
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            WorkflowStatus::Triage => "triage",
            WorkflowStatus::Assigned => "assigned",
            WorkflowStatus::InProgress => "in_progress",
            WorkflowStatus::Filed => "filed",
            WorkflowStatus::Completed => "completed",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            WorkflowStatus::Triage => "Em triagem",
            WorkflowStatus::Assigned => "Atribuído",
            WorkflowStatus::InProgress => "Em andamento",
            WorkflowStatus::Filed => "Protocolado",
            WorkflowStatus::Completed => "Cumprido",
        }
    }

    /// The state machine: the status after `action`, or `None` when the action is not allowed from here.
    pub fn after(self, action: WorkflowAction) -> Option<WorkflowStatus> {
        use WorkflowAction as A;
        use WorkflowStatus as S;
        match (self, action) {
            (S::Triage, A::Assign) => Some(S::Assigned),
            (S::Assigned, A::Assign) => Some(S::Assigned),
            (S::InProgress, A::Assign) => Some(S::InProgress),
            (S::Assigned, A::Start) => Some(S::InProgress),
            (S::InProgress, A::File) => Some(S::Filed),
            (S::Filed, A::Approve) => Some(S::Completed),
            (S::Filed, A::Return) => Some(S::InProgress),
            _ => None,
        }
    }
}

impl WorkflowAction {
    /// The verb of the message that refuses this action.
    pub fn verb(self) -> &'static str {
        match self {
            WorkflowAction::Assign => "atribuir",
            WorkflowAction::Start => "iniciar",
            WorkflowAction::File => "protocolar",
            WorkflowAction::Approve => "conferir",
            WorkflowAction::Return => "devolver",
        }
    }
}

impl Deadline {
    /// The workflow status, also for rows created outside `create_deadline_for_case` (factories, other branches)
    /// whose column is NULL: completed when `completed_at` is set, else assigned with an assignee, else triage.
    pub fn workflow(&self) -> WorkflowStatus {
        if self.completed_at.is_some() {
            return WorkflowStatus::Completed;
        }
        self.workflow_status
            .unwrap_or_else(|| WorkflowStatus::initial(self.assignee_id))
    }
}

/// The firm's deadline with this id and its case, if the user may see the case (sealed cases, #28); otherwise
/// 404, also for another firm's deadline.
pub async fn find_visible(user: &User, firm_id: i64, deadline_id: i64) -> laravel::Result<(Deadline, LegalCase)> {
    let deadline = Deadline::query()
        .filter(
            Deadline::id.eq(deadline_id)
                & Deadline::firm_id.eq(firm_id)
                & Deadline::legal_case_id.is_in(LegalCase::visible_ids(user.id, firm_id)),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let legal_case = LegalCase::find_visible(user.id, firm_id, deadline.legal_case_id).await?;
    Ok((deadline, legal_case))
}

/// Query condition for open deadlines in `status`, treating a NULL column like [`Deadline::workflow`] does.
pub fn status_condition(status: WorkflowStatus) -> laravel::db::Condition {
    let column = Deadline::workflow_status.eq(status);
    match status {
        WorkflowStatus::Triage => column | (Deadline::workflow_status.is_null() & Deadline::assignee_id.is_null()),
        WorkflowStatus::Assigned => {
            column | (Deadline::workflow_status.is_null() & Deadline::assignee_id.is_not_null())
        }
        _ => column,
    }
}

/// The court's local zone for a deadline (#103, G1): its court reference, or the case's CNJ number. Not knowing the
/// court never stops the proof of a filing, so a number that cannot be read counts like a case without one.
pub async fn court_time_zone(deadline: &Deadline, legal_case: &LegalCase) -> laravel::Result<String> {
    let court = match deadline.court_ref.as_deref().and_then(CourtRef::parse) {
        Some(court) => court,
        None => crate::models::case_court::place_of(legal_case).await?.court,
    };
    crate::models::court::time_zone_for(&court).await
}

/// Whether a filing was made after the fatal date, read in the court's local time (CPC Art. 213 parágrafo único:
/// "O horário vigente no juízo perante o qual o ato deve ser praticado será considerado para fins de atendimento do
/// prazo."; #103, G1). E.g. 00h30 of 16/03 in São Paulo is 23h30 of 15/03 in Campo Grande: on time there.
pub fn filed_after(filed_at: Timestamp, fatal: laravel::time::civil::Date, time_zone: &str) -> laravel::Result<bool> {
    Ok(filed_at.in_tz(time_zone)?.date() > fatal)
}

/// Whether `user` may review the deadline's current filing: segregation of duties, enforced here for every
/// profile (the administrator included).
pub fn is_filer(proof: &FilingProof, user: &User) -> bool {
    proof.uploaded_by_id == Some(user.id)
}

pub fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message.to_string());
    errors.into()
}

/// Parses a `datetime-local` value (`YYYY-MM-DDTHH:MM`) as São Paulo time.
pub fn parse_local_timestamp(value: &str) -> Option<Timestamp> {
    laravel::time::civil::DateTime::strptime("%Y-%m-%dT%H:%M", value.trim())
        .ok()?
        .in_tz(FIRM_TIMEZONE)
        .ok()
        .map(|zoned| zoned.timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_status_and_action_pair_follows_the_table() {
        use WorkflowAction as A;
        use WorkflowStatus as S;
        let allowed = [
            (S::Triage, A::Assign, S::Assigned),
            (S::Assigned, A::Assign, S::Assigned),
            (S::InProgress, A::Assign, S::InProgress),
            (S::Assigned, A::Start, S::InProgress),
            (S::InProgress, A::File, S::Filed),
            (S::Filed, A::Approve, S::Completed),
            (S::Filed, A::Return, S::InProgress),
        ];
        for status in WORKFLOW_STATUSES {
            for action in WORKFLOW_ACTIONS {
                let expected = allowed
                    .iter()
                    .find(|(from, act, _)| *from == status && *act == action)
                    .map(|(_, _, to)| *to);
                assert_eq!(status.after(action), expected, "{status:?} + {action:?}");
            }
        }
    }

    #[test]
    fn completed_is_terminal_and_filed_cannot_be_reassigned() {
        for action in WORKFLOW_ACTIONS {
            assert_eq!(WorkflowStatus::Completed.after(action), None);
        }
        assert_eq!(WorkflowStatus::Filed.after(WorkflowAction::Assign), None);
    }

    #[test]
    fn new_deadlines_start_in_triage_without_an_assignee() {
        assert_eq!(WorkflowStatus::initial(None), WorkflowStatus::Triage);
        assert_eq!(WorkflowStatus::initial(Some(7)), WorkflowStatus::Assigned);
    }
}

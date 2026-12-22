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

use laravel::model::update;
use laravel::prelude::Enum;
use laravel::time::{Timestamp, ToSpan};
use laravel::validation::InvalidInput;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::models::filing_proof::{NewFilingProof, REVIEW_APPROVED, REVIEW_RETURNED};
use crate::models::{Deadline, FilingProof, FirmUser, LegalCase, User, record_activity};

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
    fn verb(self) -> &'static str {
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

/// Assigns (or reassigns) a lawyer. The assignee must be an active member who manages cases and may see this case
/// (a sealed case's allow-list, #28), or they could never start or file it.
pub async fn assign(
    mut deadline: Deadline,
    legal_case: &LegalCase,
    actor: &User,
    assignee_id: i64,
) -> laravel::Result<Deadline> {
    let (from, to) = transition(&deadline, WorkflowAction::Assign)?;

    let eligible = FirmUser::active_in_firm(assignee_id, deadline.firm_id).await?.is_some()
        && FirmUser::user_has_permission(assignee_id, deadline.firm_id, MANAGE_PERMISSION).await?
        && LegalCase::can_view_id(assignee_id, deadline.firm_id, Some(legal_case.id)).await?;
    if !eligible {
        return Err(invalid(
            "assignee_id",
            "Selecione um advogado ativo do escritório, com acesso a este processo.",
        ));
    }

    let previous_assignee_id = deadline.assignee_id;
    update!(deadline {
        assignee_id: Some(assignee_id),
        workflow_status: Some(to),
    })
    .await?;
    log(
        &deadline,
        actor,
        "deadline.assigned",
        from,
        to,
        json!({ "assignee_id": assignee_id, "previous_assignee_id": previous_assignee_id }),
    )
    .await?;
    crate::services::notifications::events::notify_deadline_assigned(&deadline, legal_case, actor.id, assignee_id)
        .await?;

    Ok(deadline)
}

/// The assignee starts working on the deadline.
pub async fn start(mut deadline: Deadline, actor: &User) -> laravel::Result<Deadline> {
    let (from, to) = transition(&deadline, WorkflowAction::Start)?;
    if deadline.assignee_id != Some(actor.id) {
        return Err(invalid(
            "workflow",
            "Somente o responsável pelo prazo pode iniciar o trabalho.",
        ));
    }

    update!(deadline {
        workflow_status: Some(to)
    })
    .await?;
    log(&deadline, actor, "deadline.started", from, to, json!({})).await?;

    Ok(deadline)
}

/// Outcome of a filing: the stored proof, and whether it was filed after the fatal date (a warning, not a block).
pub struct Filing {
    pub deadline: Deadline,
    pub proof: FilingProof,
    pub late: bool,
    /// IANA zone the filing day was read in: the court's local time (#103, G1).
    pub time_zone: String,
}

/// The court's local zone for a deadline (#103, G1): its court reference, or the case's CNJ number.
pub async fn court_time_zone(deadline: &Deadline, legal_case: &LegalCase) -> laravel::Result<String> {
    let court = crate::models::deadline::court_for(deadline.court_ref.as_deref(), legal_case);
    crate::models::court::time_zone_for(&court).await
}

/// Whether a filing was made after the fatal date, read in the court's local time (CPC Art. 213 parágrafo único:
/// "O horário vigente no juízo perante o qual o ato deve ser praticado será considerado para fins de atendimento do
/// prazo."; #103, G1). E.g. 00h30 of 16/03 in São Paulo is 23h30 of 15/03 in Campo Grande: on time there.
pub fn filed_after(filed_at: Timestamp, fatal: laravel::time::civil::Date, time_zone: &str) -> laravel::Result<bool> {
    Ok(filed_at.in_tz(time_zone)?.date() > fatal)
}

/// Records the filing with its mandatory proof. The filing time may not be in the future. A filing on a day after
/// the fatal date is accepted with a warning: electronic filings count until 24h of the last day (CPC Art. 213;
/// Lei 11.419/2006 Art. 3º parágrafo único and Art. 10 §1º), and the lawyer may know of a reason the system does
/// not (e.g. a suspension not yet in the calendar).
pub async fn file(
    deadline: Deadline,
    legal_case: &LegalCase,
    actor: &User,
    new: NewFilingProof,
) -> laravel::Result<Filing> {
    transition(&deadline, WorkflowAction::File)?;
    validate_filing_time(new.filed_at)?;
    let filed_at = new.filed_at;
    let proof = Box::pin(FilingProof::store(&deadline, legal_case, actor, new)).await?;
    let (deadline, late, time_zone) = mark_filed_with_proof(deadline, legal_case, actor, proof.id, filed_at).await?;
    Ok(Filing {
        deadline,
        proof,
        late,
        time_zone,
    })
}

/// Advances an `InProgress` deadline to `Filed` for an already-stored `FilingProof` (#436).
pub async fn mark_filed_with_proof(
    mut deadline: Deadline,
    legal_case: &LegalCase,
    actor: &User,
    proof_id: i64,
    filed_at: Timestamp,
) -> laravel::Result<(Deadline, bool, String)> {
    let (from, to) = transition(&deadline, WorkflowAction::File)?;
    validate_filing_time(filed_at)?;
    let time_zone = court_time_zone(&deadline, legal_case).await?;
    let late = filed_after(filed_at, deadline.fatal_deadline, &time_zone)?;
    update!(deadline {
        workflow_status: Some(to)
    })
    .await?;
    log(
        &deadline,
        actor,
        "deadline.filed",
        from,
        to,
        json!({ "filing_proof_id": proof_id, "after_fatal_deadline": late, "time_zone": time_zone }),
    )
    .await?;
    crate::services::notifications::events::notify_deadline_filed(&deadline, legal_case, actor.id).await?;
    Ok((deadline, late, time_zone))
}

fn validate_filing_time(filed_at: Timestamp) -> laravel::Result<()> {
    // A minute of tolerance for clock drift between the browser and the server...
    if filed_at > laravel::now().timestamp() + 1.minute() {
        return Err(invalid(
            "filed_at",
            "A data e hora do protocolo não podem estar no futuro.",
        ));
    }
    Ok(())
}

/// The double-check: a second user confirms the proof matches the deadline. Only now is the deadline cumprido.
pub async fn approve(deadline: Deadline, actor: &User) -> laravel::Result<Deadline> {
    let (from, to) = transition(&deadline, WorkflowAction::Approve)?;
    let mut proof = reviewable_proof(&deadline, actor).await?;

    proof.record_review(REVIEW_APPROVED, actor, None).await?;
    log(
        &deadline,
        actor,
        "deadline.double_checked",
        from,
        to,
        json!({ "filing_proof_id": proof.id, "filed_by_id": proof.uploaded_by_id }),
    )
    .await?;
    // Sets `completed_at` and logs `deadline.completed` as in #24, so the agenda and reports read it the same way.
    let deadline = deadline.mark_completed(actor).await?;

    Ok(deadline)
}

/// The reviewer sends the filing back to work with a reason (e.g. wrong document). The reason is stored on the
/// proof (encrypted for a sealed case), never in the activity log.
pub async fn return_to_work(mut deadline: Deadline, actor: &User, reason: String) -> laravel::Result<Deadline> {
    let (from, to) = transition(&deadline, WorkflowAction::Return)?;
    let mut proof = reviewable_proof(&deadline, actor).await?;

    proof.record_review(REVIEW_RETURNED, actor, Some(reason)).await?;
    update!(deadline {
        workflow_status: Some(to)
    })
    .await?;
    log(
        &deadline,
        actor,
        "deadline.returned",
        from,
        to,
        json!({ "filing_proof_id": proof.id }),
    )
    .await?;
    if let Some(legal_case) = LegalCase::query()
        .filter(LegalCase::firm_id.eq(deadline.firm_id) & LegalCase::id.eq(deadline.legal_case_id))
        .first()
        .await?
    {
        crate::services::notifications::events::notify_deadline_returned(&deadline, &legal_case, actor.id).await?;
    }

    Ok(deadline)
}

/// Whether `user` may review the deadline's current filing: segregation of duties, enforced here for every
/// profile (the administrator included).
pub fn is_filer(proof: &FilingProof, user: &User) -> bool {
    proof.uploaded_by_id == Some(user.id)
}

async fn reviewable_proof(deadline: &Deadline, actor: &User) -> laravel::Result<FilingProof> {
    let Some(proof) = FilingProof::latest_for(deadline).await? else {
        return Err(invalid("workflow", "Este prazo não tem comprovante de protocolo."));
    };
    crate::services::sod::enforce_on_field(
        deadline.firm_id,
        actor.id,
        proof.uploaded_by_id,
        crate::services::sod::SodRule::DeadlineDoubleCheck,
        "Deadline",
        deadline.id,
        "workflow",
    )
    .await?;
    Ok(proof)
}

fn transition(deadline: &Deadline, action: WorkflowAction) -> laravel::Result<(WorkflowStatus, WorkflowStatus)> {
    // A deadline cancelled after a publication review (#91) is closed: no workflow action applies to it.
    if deadline.cancelled_at.is_some() {
        return Err(invalid(
            "workflow",
            "Este prazo foi cancelado e não admite mais andamento.",
        ));
    }
    let from = deadline.workflow();
    from.after(action).map(|to| (from, to)).ok_or_else(|| {
        invalid(
            "workflow",
            &format!(
                "Não é possível {} um prazo com situação \"{}\".",
                action.verb(),
                from.label()
            ),
        )
    })
}

async fn log(
    deadline: &Deadline,
    actor: &User,
    action: &str,
    from: WorkflowStatus,
    to: WorkflowStatus,
    extra: serde_json::Value,
) -> laravel::Result<()> {
    let mut metadata = json!({
        "legal_case_id": deadline.legal_case_id,
        "from": from.as_str(),
        "to": to.as_str(),
    });
    if let (Some(target), serde_json::Value::Object(extra)) = (metadata.as_object_mut(), extra) {
        target.extend(extra);
    }
    record_activity(
        Some(deadline.firm_id),
        Some(actor.id),
        action,
        Some("deadline"),
        Some(deadline.id),
        metadata,
    )
    .await?;
    Ok(())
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

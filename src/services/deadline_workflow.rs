//! The transitions of the deadline work workflow (#29, ADR 0015): each one checks the state machine of
//! `models::deadline_workflow` on the locked row, writes, logs and notifies. Handlers authorize the user before they call them; who may
//! review a filing is also enforced here.

use laravel::db;
use laravel::model::update;
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;

use crate::models::deadline_workflow::{WorkflowAction, WorkflowStatus, court_time_zone, filed_after, invalid};
use crate::models::filing_proof::{NewFilingProof, REVIEW_APPROVED, REVIEW_RETURNED};
use crate::models::{Deadline, FilingProof, LegalCase, User, record_activity};
use crate::services::deadline_assignees::{self, Choice};
use crate::services::filing_proofs::UploadedProof;
use crate::services::notifications::events::{
    notify_deadline_assigned, notify_deadline_filed, notify_deadline_returned,
};
use crate::services::sod::{SodRule, enforce_on_field};

/// Assigns (or reassigns) a lawyer, by the one rule of `services::deadline_assignees`.
pub async fn assign(
    deadline: Deadline,
    legal_case: &LegalCase,
    actor: &User,
    assignee_id: i64,
    add_to_team: bool,
) -> laravel::Result<Deadline> {
    let choice = Choice {
        assignee_id: Some(assignee_id),
        add_to_team,
    };
    let deadline = db::transaction(async |_| {
        let (mut deadline, step) = locked_for(&deadline, WorkflowAction::Assign).await?;
        let people = json!({ "assignee_id": assignee_id, "previous_assignee_id": deadline.assignee_id });
        deadline_assignees::settle(actor, legal_case, choice).await?;
        update!(deadline {
            assignee_id: Some(assignee_id),
            workflow_status: Some(step.to),
        })
        .await?;
        log(&deadline, actor, "deadline.assigned", step, people).await?;
        Ok(deadline)
    })
    .await?;
    notify_deadline_assigned(&deadline, legal_case, actor.id, assignee_id).await?;

    Ok(deadline)
}

/// The assignee starts working on the deadline.
pub async fn start(deadline: Deadline, actor: &User) -> laravel::Result<Deadline> {
    db::transaction(async |_| {
        let (mut deadline, step) = locked_for(&deadline, WorkflowAction::Start).await?;
        if deadline.assignee_id != Some(actor.id) {
            return Err(invalid(
                "workflow",
                "Somente o responsável pelo prazo pode iniciar o trabalho.",
            ));
        }
        update!(deadline {
            workflow_status: Some(step.to)
        })
        .await?;
        log(&deadline, actor, "deadline.started", step, json!({})).await?;
        Ok(deadline)
    })
    .await
}

/// Outcome of a filing: the stored proof, and whether it was filed after the fatal date (a warning, not a block).
pub struct Filing {
    pub deadline: Deadline,
    pub proof: FilingProof,
    pub late: bool,
    /// IANA zone the filing day was read in: the court's local time (#103, G1).
    pub time_zone: String,
}

/// Records the filing with its mandatory proof. The filing time may not be in the future. A filing on a day after
/// the fatal date is accepted with a warning: electronic filings count until 24h of the last day (CPC Art. 213;
/// Lei 11.419/2006 Art. 3º parágrafo único and Art. 10 §1º), and the lawyer may know of a reason the system does
/// not (e.g. a suspension not yet in the calendar).
///
/// The file is uploaded first; its row is written only with the filing itself, so a filing refused meanwhile leaves no
/// proof behind for the double check to read.
pub async fn file(
    deadline: Deadline,
    legal_case: &LegalCase,
    actor: &User,
    new: NewFilingProof,
) -> laravel::Result<Filing> {
    transition(&deadline, WorkflowAction::File)?;
    let filed_at = new.filed_at;
    validate_filing_time(filed_at)?;
    let proof = UploadedProof::upload(&deadline, legal_case, new, None).await?;
    let filed =
        db::transaction(async |_| Box::pin(commit_filing(&deadline, legal_case, actor, &proof, filed_at)).await).await;
    if filed.is_err() {
        proof.discard().await;
    }
    let filing = filed?;
    notify_deadline_filed(&filing.deadline, legal_case, actor.id).await?;
    Ok(filing)
}

/// Whether it is late is judged by the date in force now, not by the one read before the upload.
async fn commit_filing(
    seen: &Deadline,
    legal_case: &LegalCase,
    actor: &User,
    proof: &UploadedProof,
    filed_at: Timestamp,
) -> laravel::Result<Filing> {
    let (mut deadline, step) = locked_for(seen, WorkflowAction::File).await?;
    let time_zone = court_time_zone(&deadline, legal_case).await?;
    let late = filed_after(filed_at, deadline.fatal_deadline, &time_zone)?;
    let proof = proof.insert(&deadline, legal_case, actor).await?;
    update!(deadline {
        workflow_status: Some(step.to)
    })
    .await?;
    let extra = json!({ "filing_proof_id": proof.id, "after_fatal_deadline": late, "time_zone": time_zone });
    log(&deadline, actor, "deadline.filed", step, extra).await?;
    Ok(Filing {
        deadline,
        proof,
        late,
        time_zone,
    })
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
/// `on_screen` is the id of the proof that the person looked at.
pub async fn approve(deadline: Deadline, actor: &User, on_screen: Option<i64>) -> laravel::Result<Deadline> {
    transition(&deadline, WorkflowAction::Approve)?;
    let seen = reviewable_proof(&deadline, actor, on_screen).await?;
    db::transaction(async |_| {
        let (deadline, step) = locked_for(&deadline, WorkflowAction::Approve).await?;
        let mut proof = same_proof(&deadline, &seen).await?;
        proof.record_review(REVIEW_APPROVED, actor, None).await?;
        let extra = json!({ "filing_proof_id": proof.id, "filed_by_id": proof.uploaded_by_id });
        log(&deadline, actor, "deadline.double_checked", step, extra).await?;
        // Sets `completed_at` and logs `deadline.completed` as in #24, so the agenda and reports read it the same way.
        deadline.mark_completed(actor).await
    })
    .await
}

/// The reviewer sends the filing back to work with a reason (e.g. wrong document). The reason is stored on the
/// proof (encrypted for a sealed case), never in the activity log.
pub async fn return_to_work(
    deadline: Deadline,
    actor: &User,
    on_screen: Option<i64>,
    reason: String,
) -> laravel::Result<Deadline> {
    transition(&deadline, WorkflowAction::Return)?;
    let seen = reviewable_proof(&deadline, actor, on_screen).await?;
    let deadline = db::transaction(async |_| {
        let (mut deadline, step) = locked_for(&deadline, WorkflowAction::Return).await?;
        let mut proof = same_proof(&deadline, &seen).await?;
        proof.record_review(REVIEW_RETURNED, actor, Some(reason)).await?;
        update!(deadline {
            workflow_status: Some(step.to)
        })
        .await?;
        let extra = json!({ "filing_proof_id": proof.id });
        log(&deadline, actor, "deadline.returned", step, extra).await?;
        Ok(deadline)
    })
    .await?;
    if let Some(legal_case) = LegalCase::query()
        .filter(LegalCase::firm_id.eq(deadline.firm_id) & LegalCase::id.eq(deadline.legal_case_id))
        .first()
        .await?
    {
        notify_deadline_returned(&deadline, &legal_case, actor.id).await?;
    }

    Ok(deadline)
}

/// The proof this person may review, if it is the one they looked at: a page opened before a return and a new filing
/// shows another file. It stays outside the transaction: a refusal is logged and must stay in the log.
async fn reviewable_proof(deadline: &Deadline, actor: &User, on_screen: Option<i64>) -> laravel::Result<FilingProof> {
    let Some(proof) = FilingProof::latest_for(deadline).await? else {
        return Err(invalid("workflow", "Este prazo não tem comprovante de protocolo."));
    };
    enforce_on_field(
        deadline.firm_id,
        actor.id,
        proof.uploaded_by_id,
        SodRule::DeadlineDoubleCheck,
        "Deadline",
        deadline.id,
        "workflow",
    )
    .await?;
    if on_screen != Some(proof.id) {
        return Err(proof_changed());
    }
    Ok(proof)
}

/// The proof the person was checked against, read again on the locked deadline: a newer one needs its own check.
async fn same_proof(deadline: &Deadline, seen: &FilingProof) -> laravel::Result<FilingProof> {
    FilingProof::latest_for(deadline)
        .await?
        .filter(|proof| proof.id == seen.id)
        .ok_or_else(proof_changed)
}

fn proof_changed() -> laravel::Error {
    invalid(
        "workflow",
        "O comprovante deste prazo mudou. Recarregue a página e confira de novo.",
    )
}

/// The states before and after an action.
#[derive(Clone, Copy)]
struct Step {
    from: WorkflowStatus,
    to: WorkflowStatus,
}

/// The deadline as it is now, locked, if the action still applies to it. The row a page or a request read before may
/// have been cancelled, filed or dated again in the meantime (#519).
async fn locked_for(seen: &Deadline, action: WorkflowAction) -> laravel::Result<(Deadline, Step)> {
    let deadline = Deadline::locked(seen.firm_id, seen.id).await?;
    let step = transition(&deadline, action)?;
    Ok((deadline, step))
}

fn transition(deadline: &Deadline, action: WorkflowAction) -> laravel::Result<Step> {
    // A deadline cancelled after a publication review (#91) is closed: no workflow action applies to it.
    if deadline.cancelled_at.is_some() {
        return Err(invalid(
            "workflow",
            "Este prazo foi cancelado e não admite mais andamento.",
        ));
    }
    let from = deadline.workflow();
    from.after(action).map(|to| Step { from, to }).ok_or_else(|| {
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
    Step { from, to }: Step,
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

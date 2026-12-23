//! The transitions of the deadline work workflow (#29, ADR 0015): each one checks the state machine of
//! `models::deadline_workflow`, writes, logs and notifies. Handlers authorize the user before they call them; who may
//! review a filing is also enforced here.

use laravel::model::update;
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;

use crate::models::deadline_workflow::{
    MANAGE_PERMISSION, WorkflowAction, WorkflowStatus, court_time_zone, filed_after, invalid,
};
use crate::models::filing_proof::{NewFilingProof, REVIEW_APPROVED, REVIEW_RETURNED};
use crate::models::{Deadline, FilingProof, FirmUser, LegalCase, User, record_activity};
use crate::services::filing_proofs::FilingProofFiles;
use crate::services::notifications::events::{
    notify_deadline_assigned, notify_deadline_filed, notify_deadline_returned,
};
use crate::services::sod::{SodRule, enforce_on_field};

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
    notify_deadline_assigned(&deadline, legal_case, actor.id, assignee_id).await?;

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
    let (from, to) = transition(&deadline, WorkflowAction::File)?;
    validate_filing_time(new.filed_at)?;
    let time_zone = court_time_zone(&deadline, legal_case).await?;
    let late = filed_after(new.filed_at, deadline.fatal_deadline, &time_zone)?;
    let proof = Box::pin(FilingProof::store(&deadline, legal_case, actor, new)).await?;
    let meta = FiledDeadlineMeta {
        from,
        to,
        proof_id: proof.id,
        late,
        time_zone: &time_zone,
    };
    let deadline = commit_filed(deadline, legal_case, actor, meta).await?;
    Ok(Filing {
        deadline,
        proof,
        late,
        time_zone,
    })
}

struct FiledDeadlineMeta<'a> {
    from: WorkflowStatus,
    to: WorkflowStatus,
    proof_id: i64,
    late: bool,
    time_zone: &'a str,
}

async fn commit_filed(
    mut deadline: Deadline,
    legal_case: &LegalCase,
    actor: &User,
    meta: FiledDeadlineMeta<'_>,
) -> laravel::Result<Deadline> {
    update!(deadline {
        workflow_status: Some(meta.to)
    })
    .await?;
    let extra =
        json!({ "filing_proof_id": meta.proof_id, "after_fatal_deadline": meta.late, "time_zone": meta.time_zone });
    log(&deadline, actor, "deadline.filed", meta.from, meta.to, extra).await?;
    notify_deadline_filed(&deadline, legal_case, actor.id).await?;
    Ok(deadline)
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
        notify_deadline_returned(&deadline, &legal_case, actor.id).await?;
    }

    Ok(deadline)
}

async fn reviewable_proof(deadline: &Deadline, actor: &User) -> laravel::Result<FilingProof> {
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

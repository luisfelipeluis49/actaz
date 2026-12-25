//! The deadline page with its work workflow (#29): steps, proofs, and the actions this user may take now.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil;
use serde::Serialize;

use super::deadline_history::change_rows;
use super::deadline_move_checks::moved_publication;
use crate::http::handlers::deadlines::{MemberOption, firm_members};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::deadline::kind_of;
use crate::models::deadline_workflow::{
    FIRM_TIMEZONE, WorkflowAction, WorkflowStatus, court_time_zone, filed_after, find_visible, is_filer,
};
use crate::models::filing_proof::{FilingProofView, MAX_PROOF_KILOBYTES};
use crate::models::sealed_case_view::SURFACE_DEADLINE;
use crate::models::{Deadline, DeadlinePolicy, FilingProof, LegalCase, SealedCaseView, User};
use crate::services::deadline_assignees::{Candidates, candidates, needs_new_assignee};
use crate::services::deadline_pending::pending_decisions;
use crate::support::deadlines::{CourtRef, DeadlineKind, HAND_BASES, HandBasis, SubstantiveNature};
use crate::support::legal_notes::shown_calculation;

#[derive(Serialize)]
struct DeadlineDetail {
    id: i64,
    title: String,
    kind: String,
    /// Substantive deadlines only (#98); NULL is read as judicial.
    substantive_nature: Option<SubstantiveNature>,
    legal_case_id: i64,
    case_title: String,
    case_number: Option<String>,
    assignee_id: Option<i64>,
    assignee_name: Option<String>,
    /// Nobody answers for it, or a person who can no longer do the work (#519).
    needs_assignee: bool,
    soft_offset_days: i32,
    soft_deadline: civil::Date,
    fatal_deadline: civil::Date,
    workflow_status: WorkflowStatus,
    /// São Paulo date the deadline was cancelled (#91, #519); it is then closed.
    cancelled_on: Option<civil::Date>,
    calculation: Option<serde_json::Value>,
    /// What the forms that change the deadline send back (#519).
    revision: String,
}

#[derive(Serialize)]
struct ProofRow {
    #[serde(flatten)]
    proof: FilingProofView,
    uploaded_by_name: Option<String>,
    reviewed_by_name: Option<String>,
    download_url: String,
    /// Filed on a day after the fatal date (São Paulo time): a warning, not a block.
    after_fatal_deadline: bool,
}

/// What the current user may do now; the server enforces the same rules again on each action.
#[derive(Serialize)]
struct Abilities {
    assign: bool,
    start: bool,
    file: bool,
    check: bool,
    /// Correct it, set its date by hand, or cancel it (#519).
    change: bool,
    /// The user filed the pending proof, so the double-check must be done by someone else.
    is_filer: bool,
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params(deadline_id): Params<i64>,
    request: Request,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let (deadline, legal_case) = find_visible(&user, ctx.firm.id, deadline_id).await?;
    user.authorize(DeadlinePolicy::view, &deadline).await?;
    SealedCaseView::record(user.id, &legal_case, SURFACE_DEADLINE).await?;

    let members = firm_members(ctx.firm.id).await?;
    let proofs = FilingProof::all_for(&deadline).await?;
    let proof_rows = proof_rows(&user, &deadline, &legal_case, &proofs, &members).await?;
    let abilities = abilities(&user, &deadline, proofs_filed_by(&proofs, &user)).await;
    let assignable = match abilities.assign {
        true => candidates(&user, &legal_case).await?,
        false => Candidates::default(),
    };
    let needs_assignee = needs_new_assignee(&deadline).await?;
    let today = laravel::now().in_tz(FIRM_TIMEZONE)?.date();

    Ok(inertia::render(
        "Erp/Law/Deadlines/Show",
        props! {
            firm => ctx.firm,
            deadline => deadline_detail(&deadline, &legal_case, &members, needs_assignee)?,
            proofs => proof_rows,
            changes => change_rows(&deadline, &members).await?,
            pending => pending_decisions(&deadline).await?,
            moved_publication => moved_publication(&user, &deadline).await?,
            hand_bases => hand_bases(&deadline),
            assignable => assignable,
            abilities => abilities,
            today => today,
            warning => flashed_warning(&request),
            max_proof_kilobytes => MAX_PROOF_KILOBYTES,
        },
    )
    .without_ssr())
}

fn flashed_warning(request: &Request) -> Option<String> {
    request.session().ok()?.get::<String>("warning")
}

/// Whether the user filed the pending proof (the double-check then needs someone else).
fn proofs_filed_by(proofs: &[FilingProof], user: &User) -> bool {
    proofs
        .first()
        .filter(|p| p.review_status.is_none())
        .is_some_and(|p| is_filer(p, user))
}

pub(super) fn member_name(members: &[MemberOption], id: Option<i64>) -> Option<String> {
    id.and_then(|id| members.iter().find(|m| m.id == id))
        .map(|m| m.name.clone())
}

async fn proof_rows(
    user: &User,
    deadline: &Deadline,
    legal_case: &LegalCase,
    proofs: &[FilingProof],
    members: &[MemberOption],
) -> laravel::Result<Vec<ProofRow>> {
    let court_zone = court_time_zone(deadline, legal_case).await?;
    let mut proof_rows = Vec::with_capacity(proofs.len());
    for proof in proofs {
        if let Some(document) = crate::services::vault::by_filing_proof(deadline.firm_id, proof.id).await? {
            crate::services::vault::record_view(user.id, &document).await?;
        }
        proof_rows.push(ProofRow {
            uploaded_by_name: member_name(members, proof.uploaded_by_id),
            reviewed_by_name: member_name(members, proof.reviewed_by_id),
            download_url: format!("/erp/juridico/prazos/{}/comprovantes/{}", deadline.id, proof.id),
            after_fatal_deadline: filed_after(proof.filed_at, deadline.fatal_deadline, &court_zone)?,
            proof: proof.view()?,
        });
    }
    Ok(proof_rows)
}

async fn abilities(user: &User, deadline: &Deadline, is_filer: bool) -> Abilities {
    let status = deadline.workflow();
    // A cancelled deadline (#91) is closed: no workflow action is offered (the server refuses them too).
    let open = deadline.cancelled_at.is_none();
    let can_work = DeadlinePolicy::work(user, deadline).await && open;
    let can_check = DeadlinePolicy::double_check(user, deadline).await && open;
    Abilities {
        assign: can_work && status.after(WorkflowAction::Assign).is_some(),
        start: can_work && status.after(WorkflowAction::Start).is_some() && deadline.assignee_id == Some(user.id),
        file: can_work && status.after(WorkflowAction::File).is_some(),
        change: can_work && deadline.change_refusal().is_none(),
        check: can_check && status.after(WorkflowAction::Approve).is_some() && !is_filer,
        is_filer,
    }
}

fn deadline_detail(
    deadline: &Deadline,
    legal_case: &LegalCase,
    members: &[MemberOption],
    needs_assignee: bool,
) -> laravel::Result<DeadlineDetail> {
    let text = legal_case.text();
    Ok(DeadlineDetail {
        id: deadline.id,
        title: deadline.title.clone(),
        kind: deadline.kind.clone(),
        substantive_nature: (deadline.kind == "substantive").then(|| deadline.substantive_nature.unwrap_or_default()),
        legal_case_id: deadline.legal_case_id,
        case_title: text.title,
        case_number: text.case_number,
        assignee_id: deadline.assignee_id,
        assignee_name: member_name(members, deadline.assignee_id),
        needs_assignee,
        soft_offset_days: deadline.soft_offset_days,
        soft_deadline: deadline.soft_deadline,
        fatal_deadline: deadline.fatal_deadline,
        workflow_status: deadline.workflow(),
        cancelled_on: match deadline.cancelled_at {
            Some(at) => Some(at.in_tz(FIRM_TIMEZONE)?.date()),
            None => None,
        },
        calculation: deadline.calculation.clone().map(shown_calculation),
        revision: deadline.revision(),
    })
}

/// A ground for setting the date by hand, as the form offers it.
#[derive(Serialize)]
struct HandBasisOption {
    value: HandBasis,
    label: &'static str,
    legal_basis: &'static str,
}

fn hand_bases(deadline: &Deadline) -> Vec<HandBasisOption> {
    let kind = kind_of(deadline).unwrap_or(DeadlineKind::Procedural);
    let court = deadline
        .court_ref
        .as_deref()
        .and_then(CourtRef::parse)
        .unwrap_or_default();
    HAND_BASES
        .into_iter()
        .filter(|basis| basis.applies_to(kind))
        .map(|value| HandBasisOption {
            value,
            label: value.label(),
            legal_basis: value.legal_basis(kind, &court),
        })
        .collect()
}

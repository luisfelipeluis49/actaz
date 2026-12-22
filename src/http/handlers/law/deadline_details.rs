//! The deadline page with its work workflow (#29): steps, proofs, and the actions this user may take now.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil;
use serde::Serialize;

use crate::http::handlers::deadlines::{MemberOption, firm_members};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::deadline_workflow::{
    FIRM_TIMEZONE, MANAGE_PERMISSION, WorkflowAction, WorkflowStatus, court_time_zone, filed_after, find_visible,
    is_filer,
};
use crate::models::filing_proof::{FilingProofView, MAX_PROOF_KILOBYTES};
use crate::models::sealed_case_view::SURFACE_DEADLINE;
use crate::models::{Deadline, DeadlinePolicy, FilingProof, FirmUser, LegalCase, SealedCaseView, User};
use crate::support::deadlines::SubstantiveNature;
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
    soft_deadline: civil::Date,
    fatal_deadline: civil::Date,
    workflow_status: WorkflowStatus,
    /// São Paulo date the deadline was cancelled after a publication review (#91); it is then closed.
    cancelled_on: Option<civil::Date>,
    calculation: Option<serde_json::Value>,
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
    let assignable = if abilities.assign {
        assignable_members(&members, ctx.firm.id, &legal_case).await?
    } else {
        Vec::new()
    };
    let today = laravel::now().in_tz(FIRM_TIMEZONE)?.date();
    let warning = request
        .session()
        .ok()
        .and_then(|session| session.get::<String>("warning"));

    Ok(inertia::render(
        "Erp/Law/Deadlines/Show",
        props! {
            firm => ctx.firm,
            deadline => deadline_detail(&deadline, &legal_case, &members)?,
            proofs => proof_rows,
            assignable => assignable,
            abilities => abilities,
            today => today,
            warning => warning,
            max_proof_kilobytes => MAX_PROOF_KILOBYTES,
        },
    )
    .without_ssr())
}

/// Whether the user filed the pending proof (the double-check then needs someone else).
fn proofs_filed_by(proofs: &[FilingProof], user: &User) -> bool {
    proofs
        .first()
        .filter(|p| p.review_status.is_none())
        .is_some_and(|p| is_filer(p, user))
}

fn member_name(members: &[MemberOption], id: Option<i64>) -> Option<String> {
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
        check: can_check && status.after(WorkflowAction::Approve).is_some() && !is_filer,
        is_filer,
    }
}

fn deadline_detail(
    deadline: &Deadline,
    legal_case: &LegalCase,
    members: &[MemberOption],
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
        soft_deadline: deadline.soft_deadline,
        fatal_deadline: deadline.fatal_deadline,
        workflow_status: deadline.workflow(),
        cancelled_on: match deadline.cancelled_at {
            Some(at) => Some(at.in_tz(FIRM_TIMEZONE)?.date()),
            None => None,
        },
        calculation: deadline.calculation.clone().map(shown_calculation),
    })
}

/// Members who could take the deadline: active, managing cases, and able to see this case (sealed allow-list).
async fn assignable_members(
    members: &[MemberOption],
    firm_id: i64,
    legal_case: &LegalCase,
) -> laravel::Result<Vec<MemberOption>> {
    let mut eligible = Vec::new();
    for member in members {
        if FirmUser::user_has_permission(member.id, firm_id, MANAGE_PERMISSION).await?
            && LegalCase::can_view_id(member.id, firm_id, Some(legal_case.id)).await?
        {
            eligible.push(MemberOption {
                id: member.id,
                name: member.name.clone(),
            });
        }
    }
    Ok(eligible)
}

//! Removing a member (#105, ADR 0019): the numbers of their open work, who takes it over (#519), and the removal.

use std::collections::BTreeMap;

use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde::Serialize;
use serde_json::json;

use super::{ensure_firm_member, member_error};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::legal_case::ALL_CASES_PERMISSION;
use crate::models::profile::MEMBER_STATUS_REMOVED;
use crate::models::{FirmUser, FirmUserPolicy, User, record_activity};
use crate::services::member_handover::{
    Answer, Answers, Successor, WorkKind, hand_left_work_over, successors, visible_counts,
};
use crate::services::member_removal::{self, RemovalReport};
use crate::support::validation::field_error;

/// The value of a select that means "sem responsável".
const NOBODY: &str = "ninguem";

/// The open work of a member, for the dialogs "Remover" and "Suspender".
#[derive(Serialize)]
pub struct OpenWorkView {
    counts: BTreeMap<WorkKind, usize>,
    successors: Vec<Successor>,
    /// Whether the numbers are complete. It depends on the rights of the administrator alone, never on hidden work.
    sees_all_cases: bool,
}

pub async fn open_work(
    Authenticated(user): Authenticated<User>,
    Params(member_id): Params<i64>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;
    let member = ensure_firm_member(ctx.firm.id, member_id).await?;
    let view = OpenWorkView {
        counts: visible_counts(user.id, &member).await?,
        successors: successors(&member).await?,
        sees_all_cases: FirmUser::user_has_permission(user.id, ctx.firm.id, ALL_CASES_PERMISSION).await?,
    };
    Ok(Json(view)
        .into_response()
        .with_header("cache-control", "private, no-store"))
}

/// One answer for each kind of open work: the id of a user, or [`NOBODY`].
#[laravel::input]
#[validate(authenticated)]
pub struct RemoveMemberInput {
    pub cases: Option<String>,
    pub deadlines: Option<String>,
    pub tasks: Option<String>,
    pub agenda: Option<String>,
    pub obligations: Option<String>,
    pub opportunities: Option<String>,
    pub messages: Option<String>,
}

impl RemoveMemberInput {
    fn answers(&self) -> laravel::Result<Answers> {
        let fields = [
            (WorkKind::Cases, &self.cases),
            (WorkKind::Deadlines, &self.deadlines),
            (WorkKind::Tasks, &self.tasks),
            (WorkKind::Agenda, &self.agenda),
            (WorkKind::Obligations, &self.obligations),
            (WorkKind::Opportunities, &self.opportunities),
            (WorkKind::Messages, &self.messages),
        ];
        let mut answers = Answers::new();
        for (kind, value) in fields {
            if let Some(value) = value.as_deref().filter(|value| !value.is_empty()) {
                answers.insert(kind, answer(kind, value)?);
            }
        }
        Ok(answers)
    }
}

fn answer(kind: WorkKind, value: &str) -> laravel::Result<Answer> {
    if value == NOBODY {
        return Ok(Answer::Nobody);
    }
    value
        .parse()
        .map(Answer::Person)
        .map_err(|_| field_error(kind.as_str(), "Escolha uma pessoa da lista."))
}

/// The open work that a removed member still holds goes to the people chosen in the dialog (`member_handover`).
pub async fn hand_over_left_work(
    Authenticated(user): Authenticated<User>,
    Params(member_id): Params<i64>,
    Valid(input): Valid<RemoveMemberInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;
    let member = ensure_firm_member(ctx.firm.id, member_id).await?;
    let moved = hand_left_work_over(user.id, &member, &input.answers()?).await?;
    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "firm_user.work_handed_over",
        Some("User"),
        Some(member.user_id),
        json!({ "handed_over": moved }),
    )
    .await?;
    Ok(Redirect::to("/adm/users").with("status", "Trabalho transferido."))
}

/// A soft delete with pseudonymization (`services::member_removal`). Another firm's member is a 404; removing yourself
/// or the firm's last user manager is refused, and so is a removal that leaves open work without an answer.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(member_id): Params<i64>,
    Valid(input): Valid<RemoveMemberInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;

    let membership = ensure_firm_member(ctx.firm.id, member_id).await?;
    if membership.removed_at.is_some() || membership.status == MEMBER_STATUS_REMOVED {
        return Ok(Redirect::to("/adm/users"));
    }
    if membership.user_id == user.id {
        return Err(member_error("Você não pode remover a si mesmo do escritório."));
    }

    let report = member_removal::remove(user.id, &membership, &input.answers()?).await?;
    record_removal(&user, ctx.firm.id, membership.user_id, &report).await?;

    Ok(Redirect::to("/adm/users").with(
        "status",
        "Membro removido. Os dados pessoais dele nos registros foram substituídos por um pseudônimo.",
    ))
}

// Counts only: the removed person's name and e-mail are never logged.
async fn record_removal(
    user: &User,
    firm_id: i64,
    removed_user_id: i64,
    report: &RemovalReport,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(user.id),
        "firm_user.removed",
        Some("User"),
        Some(removed_user_id),
        json!({
            "credentials_deleted": report.credentials_deleted,
            "allow_list_entries_removed": report.allow_list_entries_removed,
            "oab_registrations_deactivated": report.oab_registrations_deactivated,
            "views_pseudonymized": report.views_pseudonymized,
            "activity_entries_pseudonymized": report.activity_entries_pseudonymized,
            "user_pseudonymized": report.user_pseudonymized,
            "handed_over": report.handed_over,
        }),
    )
    .await?;
    Ok(())
}

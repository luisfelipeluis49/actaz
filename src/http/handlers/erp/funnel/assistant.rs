use laravel::auth::Authenticated;
use laravel::db::{self, query};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::opportunity::OpportunityPolicy;
use crate::models::{User, record_activity};
use crate::services::crm_funnel::{self, field_error, find_opportunity, lock_funnel};
use crate::support::pseudonym::readable_name;

#[laravel::input]
#[validate(authenticated)]
struct AssistantInput {
    assistant_membership_id: Option<i64>,
}

pub(super) async fn set_assistant(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let firm_id = FirmContext::resolve_for_user(&user).await?.firm.id;
    let contact_id = db::transaction(async |tx| {
        // ADR 0023 lock order: firm, contact, membership, opportunity.
        lock_funnel(tx, firm_id).await?;
        let contact_id = find_opportunity(firm_id, id).await?.contact_id;
        tx.query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(contact_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let input: AssistantInput = request.parse()?;
        let assistant = load_assistant(tx, firm_id, input.assistant_membership_id).await?;
        let _: AssistantInput = request.validate().await?;
        let opportunity = crm_funnel::lock_opportunity(firm_id, id).await?;
        user.authorize(OpportunityPolicy::set_assistant, &opportunity).await?;
        ensure_supervised(assistant.as_ref(), opportunity.responsible_member_id)?;
        save_assistant(firm_id, user.id, id, input.assistant_membership_id).await?;
        Ok::<_, laravel::Error>(opportunity.contact_id)
    })
    .await?;
    Ok(Redirect::to(format!("/erp/crm/contacts/{contact_id}")))
}

/// Loads the member to assign, locked for share, or `None` when the assistant is being cleared.
async fn load_assistant(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    member_id: Option<i64>,
) -> laravel::Result<Option<crate::models::FirmUser>> {
    let Some(member_id) = member_id else {
        return Ok(None);
    };
    let member = tx
        .query("SELECT * FROM firm_user WHERE firm_id = $1 AND id = $2 FOR SHARE")
        .bind(firm_id)
        .bind(member_id)
        .select_one_as::<crate::models::FirmUser>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(Some(member))
}

/// The assistant must be an active member supervised by the opportunity's responsible member.
fn ensure_supervised(
    assistant: Option<&crate::models::FirmUser>,
    responsible_member_id: Option<i64>,
) -> laravel::Result<()> {
    let Some(member) = assistant else {
        return Ok(());
    };
    if !member.active
        || member.removed_at.is_some()
        || member.supervision_kind.is_none()
        || member.supervisor_membership_id.is_none()
        || member.supervisor_membership_id != responsible_member_id
    {
        return Err(field_error(
            "assistant_membership_id",
            "Selecione um membro ativo supervisionado pelo responsável.",
        ));
    }
    Ok(())
}

async fn save_assistant(
    firm_id: i64,
    user_id: i64,
    id: i64,
    assistant_membership_id: Option<i64>,
) -> laravel::Result<()> {
    query!(
        "UPDATE opportunities SET assistant_membership_id = {assistant_membership_id}, updated_at = now()
            WHERE firm_id = {firm_id} AND id = {id}"
    )
    .update()
    .await?;
    record_activity(
        Some(firm_id),
        Some(user_id),
        "opportunity.assistant_set",
        Some("Opportunity"),
        Some(id),
        json!({"opportunity_id": id, "assistant_membership_id": assistant_membership_id}),
    )
    .await?;
    Ok(())
}

pub(in super::super) async fn contact_opportunities(
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<Vec<ContactOpportunity>> {
    let mut opportunities = query!(
        "SELECT opportunity.id, opportunity.title, opportunity.practice_area, opportunity.responsible_member_id, opportunity.assistant_membership_id,
                responsible.name AS responsible_name, opportunity.status, opportunity.loss_reason,
                stage.name AS stage_name
            FROM opportunities AS opportunity
            JOIN funnel_stages AS stage ON stage.firm_id = opportunity.firm_id AND stage.id = opportunity.stage_id
            LEFT JOIN firm_user AS member
                ON member.firm_id = opportunity.firm_id AND member.id = opportunity.responsible_member_id
            LEFT JOIN users AS responsible ON responsible.id = member.user_id
            WHERE opportunity.firm_id = {firm_id} AND opportunity.contact_id = {contact_id}
            ORDER BY opportunity.created_at DESC, opportunity.id DESC"
    )
    .select_as::<ContactOpportunity>()
    .await?;
    for opportunity in &mut opportunities {
        opportunity.responsible_name = opportunity.responsible_name.as_deref().map(readable_name);
    }
    Ok(opportunities)
}

#[derive(db::FromRow, Serialize)]
pub(in super::super) struct ContactOpportunity {
    assistant_membership_id: Option<i64>,
    id: i64,
    title: String,
    practice_area: String,
    responsible_member_id: Option<i64>,
    responsible_name: Option<String>,
    status: String,
    loss_reason: Option<String>,
    stage_name: String,
}

#[derive(db::FromRow, Serialize)]
pub(in super::super) struct AssistantOption {
    id: i64,
    name: String,
    supervisor_membership_id: i64,
}

pub(in super::super) async fn assistant_options(
    user: &User,
    firm_id: i64,
) -> laravel::Result<Option<Vec<AssistantOption>>> {
    let Some(member) = crate::models::FirmUser::active_in_firm(user.id, firm_id).await? else {
        return Ok(None);
    };
    let profile = crate::models::Profile::find_or_fail(member.profile_id).await?;
    let supervisor_filter = match profile.name.as_str() {
        "Administrator" => None,
        "AutonomousLawyer" => Some(member.id),
        _ => return Ok(None),
    };
    query!(
        "SELECT member.id, users.name, member.supervisor_membership_id
        FROM firm_user AS member JOIN users ON users.id = member.user_id
        WHERE member.firm_id = {firm_id} AND member.active AND member.removed_at IS NULL
            AND member.supervision_kind IS NOT NULL AND member.supervisor_membership_id IS NOT NULL
            AND ({supervisor_filter}::bigint IS NULL OR member.supervisor_membership_id = {supervisor_filter}::bigint)
        ORDER BY users.name, member.id"
    )
    .select_as::<AssistantOption>()
    .await
    .map(Some)
}

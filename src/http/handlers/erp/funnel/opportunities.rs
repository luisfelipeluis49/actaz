use laravel::auth::Authenticated;
use laravel::db::{self, query};
use laravel::inertia::{self};
use laravel::prelude::*;
use serde_json::json;

use super::super::intake_checklists;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::contact::{can_perform_legal_triage, find_contact};
use crate::models::funnel_stage::FunnelStage;
use crate::models::opportunity::{LOSS_REASONS, Opportunity, OpportunityPolicy, PRACTICE_AREAS};
use crate::models::{User, record_activity};
use crate::services::crm_conflicts;
use crate::services::crm_funnel::{self, field_error, find_opportunity, find_stage, lock_funnel};
use crate::services::funnel_board::BOARD;

#[laravel::input]
#[validate(authenticated)]
struct MoveInput {
    stage_id: i64,
    loss_reason: Option<String>,
}

pub(super) async fn move_card(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    let (newly_won, conflict_response) =
        db::transaction(async |tx| move_card_tx(tx, &user, &ctx, id, request).await).await?;
    if let Some(response) = conflict_response {
        return Ok(response);
    }
    if newly_won {
        warn_intake_pending(firm_id, id).await;
    }
    Ok(Redirect::to(BOARD).into_response())
}

/// Runs inside the funnel transaction. Returns whether the card was newly won, or the conflict
/// response to send instead of moving it.
async fn move_card_tx(
    tx: &mut db::Transaction<'_>,
    user: &User,
    ctx: &FirmContext,
    id: i64,
    request: Request,
) -> laravel::Result<(bool, Option<Response>)> {
    let firm_id = ctx.firm.id;
    lock_funnel(tx, firm_id).await?;
    let opportunity = find_opportunity(firm_id, id).await?;
    lock_contact(firm_id, opportunity.contact_id).await?;
    if opportunity.status != "open" {
        // Reopening asks whether the person can still take it, and a membership is locked before its opportunities.
        crm_funnel::hold_eligible_member(firm_id, opportunity.responsible_member_id).await?;
    }
    let opportunity = crm_funnel::lock_opportunity(firm_id, id).await?;
    let assisted = OpportunityPolicy::assist(user, &opportunity).await;
    if !assisted {
        if ctx.membership.supervision_kind.is_some() {
            return Err(laravel::abort(403));
        }
        user.authorize(OpportunityPolicy::manage, firm_id).await?;
    }
    let input: MoveInput = request.validate().await?;
    let stage = find_stage(firm_id, input.stage_id).await?;
    let current_stage = find_stage(firm_id, opportunity.stage_id).await?;
    check_move_permitted(ctx, assisted, &stage, &current_stage).await?;
    let reason = input.loss_reason.as_deref();
    validate_loss_reason(&stage, reason)?;
    let newly_won = stage.kind == "won" && stage.id != opportunity.stage_id;
    if let Some(report) = crm_funnel::move_to_stage(opportunity, stage, user, reason).await? {
        let message = report.message.unwrap_or(crm_conflicts::BLOCK_MESSAGE);
        let mut body = json!(report);
        body["message"] = json!(message);
        let response = super::super::opportunity_conflicts::json_response(StatusCode::CONFLICT, body);
        return Ok((false, Some(response)));
    }
    Ok((newly_won, None))
}

/// Assisted members may only move cards between open stages; lawyer-only stages need legal triage,
/// and a closed card must be reopened before it moves to another outcome.
async fn check_move_permitted(
    ctx: &FirmContext,
    assisted: bool,
    stage: &FunnelStage,
    current_stage: &FunnelStage,
) -> laravel::Result<()> {
    if (assisted && (stage.kind != "open" || current_stage.kind != "open"))
        || (!assisted && (stage.lawyer_only || current_stage.lawyer_only) && !can_perform_legal_triage(ctx).await?)
    {
        return Err(laravel::abort(403));
    }
    if current_stage.id != stage.id && current_stage.kind != "open" && stage.kind != "open" {
        return Err(field_error(
            "stage_id",
            "Reabra a oportunidade antes de registrar outro desfecho.",
        ));
    }
    Ok(())
}

/// Locks the contact row that owns the card (ADR 0023 lock order).
async fn lock_contact(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    query!("SELECT id FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id} FOR UPDATE")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

/// A loss needs a valid reason; any other stage must not carry one.
fn validate_loss_reason(stage: &FunnelStage, reason: Option<&str>) -> laravel::Result<()> {
    if stage.kind == "lost" && !reason.is_some_and(|value| LOSS_REASONS.contains(&value)) {
        return Err(field_error("loss_reason", "Selecione um motivo de perda válido."));
    }
    if stage.kind != "lost" && reason.is_some() {
        return Err(field_error(
            "loss_reason",
            "Informe o motivo somente ao registrar uma perda.",
        ));
    }
    Ok(())
}

/// Warns about required intake items left open on a newly won card.
async fn warn_intake_pending(firm_id: i64, id: i64) {
    // The move has already committed, so the warning is best effort.
    match intake_checklists::required_pending(firm_id, id).await {
        Ok(items) if !items.is_empty() => {
            if inertia::flash("intake_pending_items", items).is_err() {
                tracing::warn!(firm_id, opportunity_id = id, "could not flash intake checklist warning");
            }
        }
        Ok(_) => {}
        Err(_) => tracing::warn!(firm_id, opportunity_id = id, "intake checklist warning unavailable"),
    }
}

#[laravel::input]
#[validate(authenticated)]
struct OpportunityInput {
    #[validate(required.message("Informe um título curto."), max_length(80).message("Use até :max caracteres."))]
    title: String,
    practice_area: String,
    responsible_member_id: Option<i64>,
}

impl OpportunityInput {
    /// `stored` is the opportunity being edited.
    async fn validate_fields(&self, firm_id: i64, stored: Option<&Opportunity>) -> laravel::Result<()> {
        if !PRACTICE_AREAS.contains(&self.practice_area.as_str()) {
            return Err(field_error("practice_area", "Selecione uma área de atuação válida."));
        }
        // A won or lost opportunity may keep the person it had, also one who has left (#519).
        let kept = stored.is_some_and(|stored| {
            stored.status != "open" && stored.responsible_member_id == self.responsible_member_id
        });
        if self.responsible_member_id.is_none() || kept {
            return Ok(());
        }
        match crm_funnel::hold_eligible_member(firm_id, self.responsible_member_id).await? {
            Some(_) => Ok(()),
            None => Err(field_error(
                "responsible_member_id",
                "Selecione um advogado ativo do escritório.",
            )),
        }
    }
}

async fn authorize_legal_edit(user: &User, ctx: &FirmContext) -> laravel::Result<()> {
    user.authorize(OpportunityPolicy::manage, ctx.firm.id).await?;
    if !can_perform_legal_triage(ctx).await? {
        return Err(laravel::abort(403));
    }
    Ok(())
}

pub(super) async fn store(
    Authenticated(user): Authenticated<User>,
    Params(contact_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    find_contact(firm_id, contact_id).await?;
    authorize_legal_edit(&user, &ctx).await?;
    let input: OpportunityInput = request.validate().await?;
    db::transaction(async |tx| {
        lock_funnel(tx, firm_id).await?;
        input.validate_fields(firm_id, None).await?;
        let stage_id = crm_funnel::first_open_stage(firm_id).await?.id;
        let title = input.title.trim();
        let opportunity_id = query!("INSERT INTO opportunities (firm_id, contact_id, stage_id, title, practice_area, responsible_member_id)
                VALUES ({firm_id}, {contact_id}, {stage_id}, {title}, {input.practice_area}, {input.responsible_member_id})
                RETURNING id")
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
        crm_funnel::log_created(
            firm_id,
            Some(user.id),
            opportunity_id,
            contact_id,
            stage_id,
            input.responsible_member_id,
        )
        .await
    }).await?;

    Ok(Redirect::to(format!("/erp/crm/contacts/{contact_id}")))
}

pub(super) async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    let contact_id = find_opportunity(firm_id, id).await?.contact_id;
    authorize_legal_edit(&user, &ctx).await?;
    let input: OpportunityInput = request.validate().await?;
    db::transaction(async |tx| update_tx(tx, &user, firm_id, id, contact_id, input).await).await?;

    Ok(Redirect::to(format!("/erp/crm/contacts/{contact_id}")))
}

/// Runs inside the transaction: locks the funnel and the card, saves the edit, then logs it.
async fn update_tx(
    tx: &mut db::Transaction<'_>,
    user: &User,
    firm_id: i64,
    id: i64,
    contact_id: i64,
    input: OpportunityInput,
) -> laravel::Result<()> {
    lock_funnel(tx, firm_id).await?;
    // The funnel lock keeps the stage and the person of a closed opportunity as they are.
    let stored = find_opportunity(firm_id, id).await?;
    // A membership demotion locks the member before clearing assigned opportunities.
    input.validate_fields(firm_id, Some(&stored)).await?;
    let previous_member = tx
        .query("SELECT responsible_member_id FROM opportunities WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(id)
        .scalar::<Option<i64>>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let title = input.title.trim();
    query!(
        "UPDATE opportunities
            SET title = {title}, practice_area = {input.practice_area},
                responsible_member_id = {input.responsible_member_id}, updated_at = now()
            WHERE firm_id = {firm_id} AND id = {id}"
    )
    .update()
    .await?;
    log_update(
        firm_id,
        user.id,
        id,
        contact_id,
        previous_member,
        input.responsible_member_id,
    )
    .await
}

/// Audit entries for an edited card; a second entry records a change of responsible member.
async fn log_update(
    firm_id: i64,
    user_id: i64,
    id: i64,
    contact_id: i64,
    previous_member: Option<i64>,
    responsible_member_id: Option<i64>,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(user_id),
        "opportunity.updated",
        Some("Opportunity"),
        Some(id),
        json!({
            "contact_id": contact_id,
            "from_responsible_member_id": previous_member,
            "to_responsible_member_id": responsible_member_id,
        }),
    )
    .await?;
    if previous_member != responsible_member_id {
        crm_funnel::log_reassigned(firm_id, user_id, id, previous_member, responsible_member_id).await?;
    }
    Ok(())
}

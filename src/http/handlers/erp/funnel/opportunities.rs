use laravel::auth::Authenticated;
use laravel::db::{self, query};
use laravel::inertia::{self};
use laravel::prelude::*;
use serde_json::json;

use super::super::contacts::{can_perform_legal_triage, find_contact};
use super::super::intake_checklists;
use super::BOARD;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::opportunity::{LOSS_REASONS, OpportunityPolicy, PRACTICE_AREAS};
use crate::models::{User, record_activity};
use crate::services::crm_conflicts;
use crate::services::crm_funnel::{self, field_error, find_opportunity, find_stage, lock_funnel};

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
    let (newly_won, conflict_response) = db::transaction(async |tx| {
        lock_funnel(tx, firm_id).await?;
        let opportunity = find_opportunity(firm_id, id).await?;
        let contact_id = opportunity.contact_id;
        query!("SELECT id FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id} FOR UPDATE")
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let opportunity = crm_funnel::lock_opportunity(firm_id, id).await?;
        let assisted = OpportunityPolicy::assist(&user, &opportunity).await;
        if !assisted {
            if ctx.membership.supervision_kind.is_some() {
                return Err(laravel::abort(403));
            }
            user.authorize(OpportunityPolicy::manage, firm_id).await?;
        }
        let input: MoveInput = request.validate().await?;
        let stage = find_stage(firm_id, input.stage_id).await?;
        let current_stage = find_stage(firm_id, opportunity.stage_id).await?;
        if (assisted && (stage.kind != "open" || current_stage.kind != "open"))
            || (!assisted
                && (stage.lawyer_only || current_stage.lawyer_only)
                && !can_perform_legal_triage(&ctx).await?)
        {
            return Err(laravel::abort(403));
        }
        if current_stage.id != stage.id && current_stage.kind != "open" && stage.kind != "open" {
            return Err(field_error(
                "stage_id",
                "Reabra a oportunidade antes de registrar outro desfecho.",
            ));
        }

        let reason = input.loss_reason.as_deref();
        if stage.kind == "lost" && !reason.is_some_and(|value| LOSS_REASONS.contains(&value)) {
            return Err(field_error("loss_reason", "Selecione um motivo de perda válido."));
        }
        if stage.kind != "lost" && reason.is_some() {
            return Err(field_error(
                "loss_reason",
                "Informe o motivo somente ao registrar uma perda.",
            ));
        }
        let newly_won = stage.kind == "won" && stage.id != opportunity.stage_id;
        if let Some(report) = crm_funnel::move_to_stage(opportunity, stage, &user, reason).await? {
            let message = report.message.unwrap_or(crm_conflicts::BLOCK_MESSAGE);
            let mut body = json!(report);
            body["message"] = json!(message);
            return Ok((
                false,
                Some(super::super::opportunity_conflicts::json_response(
                    StatusCode::CONFLICT,
                    body,
                )),
            ));
        }
        Ok((newly_won, None))
    })
    .await?;
    if let Some(response) = conflict_response {
        return Ok(response);
    }
    // The move has already committed, so the warning is best effort.
    if newly_won {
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
    Ok(Redirect::to(BOARD).into_response())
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
    async fn validate_fields(&self, tx: &mut db::Transaction<'_>, firm_id: i64) -> laravel::Result<()> {
        if !PRACTICE_AREAS.contains(&self.practice_area.as_str()) {
            return Err(field_error("practice_area", "Selecione uma área de atuação válida."));
        }
        if let Some(id) = self.responsible_member_id {
            let member = tx
                .query(
                    "SELECT profiles.name FROM firm_user AS member
                JOIN profiles ON profiles.id = member.profile_id
                WHERE member.firm_id = $1 AND member.id = $2 AND member.active
                FOR SHARE OF member",
                )
                .bind(firm_id)
                .bind(id)
                .scalar::<String>()
                .await?;
            if !matches!(member.as_deref(), Some("Administrator" | "AutonomousLawyer")) {
                return Err(field_error(
                    "responsible_member_id",
                    "Selecione um advogado ativo do escritório.",
                ));
            }
        }
        Ok(())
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
        input.validate_fields(tx, firm_id).await?;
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
    let opportunity = find_opportunity(firm_id, id).await?;
    authorize_legal_edit(&user, &ctx).await?;
    let input: OpportunityInput = request.validate().await?;
    db::transaction(async |tx| {
        lock_funnel(tx, firm_id).await?;
        // A membership demotion locks the member before clearing assigned opportunities.
        input.validate_fields(tx, firm_id).await?;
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
        record_activity(
            Some(firm_id),
            Some(user.id),
            "opportunity.updated",
            Some("Opportunity"),
            Some(id),
            json!({
                "contact_id": opportunity.contact_id,
                "from_responsible_member_id": previous_member,
                "to_responsible_member_id": input.responsible_member_id,
            }),
        )
        .await?;
        if previous_member != input.responsible_member_id {
            record_activity(
                Some(firm_id),
                Some(user.id),
                "opportunity.reassigned",
                Some("Opportunity"),
                Some(id),
                json!({
                    "from_responsible_member_id": previous_member,
                    "to_responsible_member_id": input.responsible_member_id,
                }),
            )
            .await?;
        }
        Ok::<_, laravel::Error>(())
    })
    .await?;

    Ok(Redirect::to(format!("/erp/crm/contacts/{}", opportunity.contact_id)))
}

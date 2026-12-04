use laravel::db::{AnyTransaction, query};
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::events::{OpportunityLost, OpportunityStageChanged, OpportunityWon};
use crate::models::funnel_stage::FunnelStage;
use crate::models::opportunity::Opportunity;
use crate::models::record_activity;

pub const INTAKE_TITLE: &str = "Atendimento inicial";

pub fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

/// Serialize stage configuration and writes that place opportunities into stages.
pub async fn lock_funnel(tx: &mut AnyTransaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id = $1 FOR NO KEY UPDATE")
        .bind(firm_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

pub async fn first_open_stage(firm_id: i64) -> laravel::Result<FunnelStage> {
    FunnelStage::query()
        .filter(FunnelStage::firm_id.eq(firm_id) & FunnelStage::kind.eq("open"))
        .order_by(FunnelStage::position.asc())
        .first_or_fail()
        .await
}

pub async fn find_opportunity(firm_id: i64, id: i64) -> laravel::Result<Opportunity> {
    Opportunity::query()
        .filter(Opportunity::firm_id.eq(firm_id) & Opportunity::id.eq(id))
        .first_or_fail()
        .await
}

pub async fn find_stage(firm_id: i64, id: i64) -> laravel::Result<FunnelStage> {
    FunnelStage::query()
        .filter(FunnelStage::firm_id.eq(firm_id) & FunnelStage::id.eq(id))
        .first_or_fail()
        .await
}

pub async fn create_initial_opportunity(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let stage_id = first_open_stage(firm_id).await?.id;
    query!(
        "INSERT INTO opportunities (firm_id, contact_id, stage_id, title)
            VALUES ({firm_id}, {contact_id}, {stage_id}, {INTAKE_TITLE})"
    )
    .statement()
    .await?;
    Ok(())
}

pub async fn move_to_stage(
    opportunity: Opportunity,
    stage: FunnelStage,
    actor_user_id: i64,
    loss_reason: Option<&str>,
) -> laravel::Result<()> {
    if opportunity.stage_id == stage.id {
        return Ok(());
    }
    let firm_id = opportunity.firm_id;
    let opportunity_id = opportunity.id;
    let contact_id = opportunity.contact_id;
    let status = stage.kind.as_str();
    let stage_id = stage.id;
    // TODO(#113): lost_at starts the six-month retention clock for a lost lead (rule 4).
    query!(
        "UPDATE opportunities
            SET stage_id = {stage_id}, status = {status}::varchar,
                won_at = CASE WHEN {status}::varchar = 'won' THEN now() END,
                lost_at = CASE WHEN {status}::varchar = 'lost' THEN now() END,
                loss_reason = {loss_reason}, updated_at = now()
            WHERE firm_id = {firm_id} AND id = {opportunity_id}"
    )
    .update()
    .await?;

    if status == "won" {
        // TODO(#114): Run the conflict check under the contact lock and block conversion on a match.
        query!(
            "UPDATE contacts SET contact_type = 'client', status = 'converted', updated_at = now()
                WHERE firm_id = {firm_id} AND id = {contact_id} AND contact_type = 'lead'"
        )
        .update()
        .await?;
    }

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "opportunity.stage_changed",
        Some("Opportunity"),
        Some(opportunity_id),
        json!({
            "from_stage_id": opportunity.stage_id,
            "to_stage_id": stage_id,
            "reopened": opportunity.status != "open" && status == "open",
        }),
    )
    .await?;
    OpportunityStageChanged {
        firm_id,
        opportunity_id,
        from_stage_id: opportunity.stage_id,
        to_stage_id: stage_id,
    }
    .dispatch()
    .await?;

    if status != "open" {
        let action = if status == "won" {
            "opportunity.won"
        } else {
            "opportunity.lost"
        };
        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            action,
            Some("Opportunity"),
            Some(opportunity_id),
            json!({}),
        )
        .await?;
        if status == "won" {
            OpportunityWon {
                firm_id,
                opportunity_id,
            }
            .dispatch()
            .await?;
        } else {
            OpportunityLost {
                firm_id,
                opportunity_id,
            }
            .dispatch()
            .await?;
        }
    }
    Ok(())
}

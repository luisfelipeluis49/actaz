use laravel::db::{AnyTransaction, query};
use laravel::time::civil::Date;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::events::{OpportunityLost, OpportunityStageChanged, OpportunityWon};
use crate::models::funnel_stage::FunnelStage;
use crate::models::opportunity::Opportunity;
use crate::services::follow_ups;
use crate::models::{User, record_activity};
use crate::services::crm_conflicts;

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

pub async fn create_initial_opportunity(
    firm_id: i64,
    contact_id: i64,
    requested_on: Date,
    actor_user_id: Option<i64>,
) -> laravel::Result<()> {
    let stage_id = first_open_stage(firm_id).await?.id;
    let opportunity_id = query!(
        "INSERT INTO opportunities (firm_id, contact_id, stage_id, title)
            VALUES ({firm_id}, {contact_id}, {stage_id}, {INTAKE_TITLE}) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))?;
    log_created(firm_id, actor_user_id, opportunity_id, contact_id, stage_id, None).await?;
    // Rule 7: the lead asked for service, so the intake opportunity gets its three follow-ups (#36, ADR 0024).
    follow_ups::schedule_for_intake(firm_id, opportunity_id, contact_id, requested_on, actor_user_id).await
}

/// Records a new opportunity with internal ids only; titles are firm-entered text and stay out of the log.
pub async fn log_created(
    firm_id: i64,
    actor_user_id: Option<i64>,
    opportunity_id: i64,
    contact_id: i64,
    stage_id: i64,
    responsible_member_id: Option<i64>,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        actor_user_id,
        "opportunity.created",
        Some("Opportunity"),
        Some(opportunity_id),
        json!({
            "contact_id": contact_id,
            "stage_id": stage_id,
            "responsible_member_id": responsible_member_id,
        }),
    )
    .await?;
    Ok(())
}

/// A won matter or a linked case grounds keeping sensitive triage data for the exercise of rights in
/// proceedings (LGPD art. 11, II, "d"; rules 1 and 3). The contact type is not evidence of either.
pub async fn has_proceedings_ground(firm_id: i64, contact_id: i64) -> laravel::Result<bool> {
    Ok(query!(
        "SELECT EXISTS (
                SELECT 1 FROM opportunities
                WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND status = 'won'
            ) OR EXISTS (
                SELECT 1 FROM legal_cases WHERE firm_id = {firm_id} AND contact_id = {contact_id}
            )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false))
}

pub async fn move_to_stage(
    opportunity: Opportunity,
    stage: FunnelStage,
    actor: &User,
    loss_reason: Option<&str>,
) -> laravel::Result<Option<crm_conflicts::Report>> {
    if opportunity.stage_id == stage.id {
        return Ok(None);
    }
    let actor_user_id = actor.id;
    let firm_id = opportunity.firm_id;
    let opportunity_id = opportunity.id;
    let contact_id = opportunity.contact_id;
    let status = stage.kind.as_str();
    let stage_id = stage.id;
    // Lock order: firm (lock_funnel), then contact. Consent revocation locks the same contact row, so a
    // conversion or its reversal and a revocation never see each other half done.
    query!("SELECT id FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id} FOR UPDATE")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if status == "won" {
        let screening = crm_conflicts::screen(&opportunity, actor, true).await?;
        if screening.report.unresolved {
            crm_conflicts::log(&opportunity, actor, "opportunity.conflict_blocked", json!({})).await?;
            return Ok(Some(screening.report));
        }
    }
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
        // Rule 1: a client's engagement rests on LGPD art. 7º V, recorded as in #117; art. 7º VI and
        // art. 11 II "d" cover the proceedings activity (ADR 0021).
        let converted = query!(
            "UPDATE contacts
                SET contact_type = 'client', status = 'converted', legal_basis = 'lgpd_7_v', updated_at = now()
                WHERE firm_id = {firm_id} AND id = {contact_id} AND contact_type = 'lead'"
        )
        .update()
        .await?;
        if converted > 0 {
            log_contact(firm_id, actor_user_id, contact_id, "contact.converted", opportunity_id).await?;
        }
    } else if status == "open" && opportunity.status == "won" {
        // Only a funnel conversion sets `converted`, so clients registered otherwise are never demoted. The
        // lead's earlier status isn't stored; `active` reflects a lead already in service.
        let reverted = query!(
            "UPDATE contacts
                SET contact_type = 'lead', status = 'active', legal_basis = 'lgpd_7_v', updated_at = now()
                WHERE firm_id = {firm_id} AND id = {contact_id}
                    AND contact_type = 'client' AND status = 'converted'
                    AND NOT EXISTS (
                        SELECT 1 FROM opportunities
                        WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND status = 'won'
                    )
                    AND NOT EXISTS (
                        SELECT 1 FROM legal_cases WHERE firm_id = {firm_id} AND contact_id = {contact_id}
                    )"
        )
        .update()
        .await?;
        if reverted > 0 {
            log_contact(
                firm_id,
                actor_user_id,
                contact_id,
                "contact.reverted_to_lead",
                opportunity_id,
            )
            .await?;
        }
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
    Ok(None)
}

async fn log_contact(
    firm_id: i64,
    actor_user_id: i64,
    contact_id: i64,
    action: &str,
    opportunity_id: i64,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        action,
        Some("contact"),
        Some(contact_id),
        json!({ "opportunity_id": opportunity_id }),
    )
    .await?;
    Ok(())
}

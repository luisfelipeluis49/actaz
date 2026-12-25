use laravel::db::{Transaction, query};
use laravel::time::civil::Date;
use serde_json::json;

use crate::events::{OpportunityLost, OpportunityStageChanged, OpportunityWon};
use crate::models::funnel_stage::FunnelStage;
use crate::models::opportunity::Opportunity;
pub use crate::models::opportunity::find_opportunity;
use crate::models::{User, record_activity};
use crate::services::{crm_conflicts, follow_ups};
pub use crate::support::validation::field_error;

pub const INTAKE_TITLE: &str = "Atendimento inicial";

/// Serialize stage configuration and writes that place opportunities into stages.
pub async fn lock_funnel(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id = $1 FOR NO KEY UPDATE")
        .bind(firm_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

/// Locks the firm no more than an insert of its data does. For transactions that lock other rows before they insert:
/// finance takes the firm first, and exclusively. The removal of a member takes it first too, but lets an insert pass.
pub async fn hold_firm(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id = $1 FOR KEY SHARE")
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

pub async fn lock_opportunity(firm_id: i64, id: i64) -> laravel::Result<Opportunity> {
    query!("SELECT * FROM opportunities WHERE firm_id = {firm_id} AND id = {id} FOR UPDATE")
        .select_one_as::<Opportunity>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

pub async fn find_stage(firm_id: i64, id: i64) -> laravel::Result<FunnelStage> {
    FunnelStage::query()
        .filter(FunnelStage::firm_id.eq(firm_id) & FunnelStage::id.eq(id))
        .first_or_fail()
        .await
}

/// The opportunity of a new contact, with its three follow-ups (rule 7, #36, ADR 0024).
pub async fn create_initial_opportunity(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    requested_on: Date,
    actor_user_id: Option<i64>,
    practice_area: &str,
) -> laravel::Result<()> {
    let opportunity_id = create_opportunity(tx, firm_id, contact_id, actor_user_id, practice_area).await?;
    follow_ups::schedule_for_intake(firm_id, opportunity_id, contact_id, requested_on, actor_user_id).await
}

/// An opportunity in the first stage, given to the next lawyer of the distribution. A known contact gets no follow-ups
/// with it: the hourly sweep takes every earlier entry of the contact for a reply and would cancel them.
pub async fn create_opportunity(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    actor_user_id: Option<i64>,
    practice_area: &str,
) -> laravel::Result<i64> {
    // Keep the intake queries off the stack of callers that compose several transactions.
    Box::pin(async {
        let candidate = lock_distribution_candidate(tx, firm_id, practice_area).await?;
        let member_id = candidate.as_ref().map(|candidate| candidate.id);
        let stage_id = first_open_stage(firm_id).await?.id;
        let opportunity_id = query!(
            "INSERT INTO opportunities (firm_id, contact_id, stage_id, title, practice_area, responsible_member_id)
                VALUES ({firm_id}, {contact_id}, {stage_id}, {INTAKE_TITLE}, {practice_area}, {member_id}) RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
        log_created(firm_id, actor_user_id, opportunity_id, contact_id, stage_id, member_id).await?;
        if let Some(candidate) = candidate {
            record_auto_assignment(tx, firm_id, opportunity_id, actor_user_id, candidate).await?;
        }
        Ok(opportunity_id)
    })
    .await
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
    let (firm_id, contact_id) = (opportunity.firm_id, opportunity.contact_id);
    let status = stage.kind.as_str();
    let reopened = status == "open" && opportunity.status != "open";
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
    if reopened {
        release_from_ineligible_person(&opportunity, actor.id).await?;
    }
    update_stage(&opportunity, &stage, loss_reason).await?;
    if status == "won" {
        convert_contact(&opportunity, actor.id).await?;
    } else if status == "open" && opportunity.status == "won" {
        revert_contact(&opportunity, actor.id).await?;
    }
    announce_stage_change(&opportunity, &stage, actor.id).await?;
    Ok(None)
}

/// The member, if they may be responsible for an open opportunity: active, and a lawyer by profile (EOAB art. 1º II).
/// Holds the membership until the commit, so that the end of it waits and then finds the opportunity open.
pub async fn hold_eligible_member(firm_id: i64, member_id: Option<i64>) -> laravel::Result<Option<i64>> {
    query!(
        "SELECT member.id FROM firm_user AS member JOIN profiles ON profiles.id = member.profile_id
         WHERE member.firm_id = {firm_id} AND member.id = {member_id} AND member.active
            AND profiles.name IN ('Administrator', 'AutonomousLawyer')
         FOR SHARE OF member"
    )
    .scalar::<i64>()
    .await
}

/// A closed opportunity keeps its person, also one who has left. Reopened, it is work again and needs somebody who can
/// do it, so it comes back without a person (#519).
async fn release_from_ineligible_person(opportunity: &Opportunity, actor_user_id: i64) -> laravel::Result<()> {
    let (firm_id, opportunity_id, member_id) = (opportunity.firm_id, opportunity.id, opportunity.responsible_member_id);
    if member_id.is_none() || hold_eligible_member(firm_id, member_id).await?.is_some() {
        return Ok(());
    }
    query!(
        "UPDATE opportunities SET responsible_member_id = NULL, updated_at = now()
            WHERE firm_id = {firm_id} AND id = {opportunity_id}"
    )
    .update()
    .await?;
    log_reassigned(firm_id, actor_user_id, opportunity_id, member_id, None).await
}

/// Records that an opportunity went to another person, or to nobody.
pub async fn log_reassigned(
    firm_id: i64,
    actor_user_id: i64,
    opportunity_id: i64,
    from: Option<i64>,
    to: Option<i64>,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "opportunity.reassigned",
        Some("Opportunity"),
        Some(opportunity_id),
        json!({ "from_responsible_member_id": from, "to_responsible_member_id": to }),
    )
    .await?;
    Ok(())
}

async fn update_stage(
    opportunity: &Opportunity,
    stage: &FunnelStage,
    loss_reason: Option<&str>,
) -> laravel::Result<()> {
    let (firm_id, opportunity_id) = (opportunity.firm_id, opportunity.id);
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
    Ok(())
}

/// Rule 1: a client's engagement rests on LGPD art. 7º V, recorded as in #117; art. 7º VI and
/// art. 11 II "d" cover the proceedings activity (ADR 0021).
async fn convert_contact(opportunity: &Opportunity, actor_user_id: i64) -> laravel::Result<()> {
    let (firm_id, contact_id) = (opportunity.firm_id, opportunity.contact_id);
    let converted = query!(
        "UPDATE contacts
            SET contact_type = 'client', status = 'converted', legal_basis = 'lgpd_7_v', updated_at = now()
            WHERE firm_id = {firm_id} AND id = {contact_id} AND contact_type = 'lead'"
    )
    .update()
    .await?;
    if converted > 0 {
        log_contact(firm_id, actor_user_id, contact_id, "contact.converted", opportunity.id).await?;
    }
    Ok(())
}

/// Only a funnel conversion sets `converted`, so clients registered otherwise are never demoted. The
/// lead's earlier status isn't stored; `active` reflects a lead already in service.
async fn revert_contact(opportunity: &Opportunity, actor_user_id: i64) -> laravel::Result<()> {
    let (firm_id, contact_id) = (opportunity.firm_id, opportunity.contact_id);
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
        let action = "contact.reverted_to_lead";
        log_contact(firm_id, actor_user_id, contact_id, action, opportunity.id).await?;
    }
    Ok(())
}

async fn announce_stage_change(
    opportunity: &Opportunity,
    stage: &FunnelStage,
    actor_user_id: i64,
) -> laravel::Result<()> {
    let (firm_id, opportunity_id) = (opportunity.firm_id, opportunity.id);
    let status = stage.kind.as_str();
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "opportunity.stage_changed",
        Some("Opportunity"),
        Some(opportunity_id),
        json!({
            "from_stage_id": opportunity.stage_id,
            "to_stage_id": stage.id,
            "reopened": opportunity.status != "open" && status == "open",
        }),
    )
    .await?;
    OpportunityStageChanged {
        firm_id,
        opportunity_id,
        from_stage_id: opportunity.stage_id,
        to_stage_id: stage.id,
    }
    .dispatch()
    .await?;
    if status != "open" {
        announce_outcome(firm_id, opportunity_id, actor_user_id, status == "won").await?;
    }
    Ok(())
}

async fn announce_outcome(firm_id: i64, opportunity_id: i64, actor_user_id: i64, won: bool) -> laravel::Result<()> {
    let action = if won { "opportunity.won" } else { "opportunity.lost" };
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        action,
        Some("Opportunity"),
        Some(opportunity_id),
        json!({}),
    )
    .await?;
    if won {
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
    Ok(())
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

#[derive(laravel::db::FromRow)]
struct DistributionCandidate {
    id: i64,
    score: i64,
    candidate_count: i64,
}

async fn lock_distribution_candidate(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    practice_area: &str,
) -> laravel::Result<Option<DistributionCandidate>> {
    let candidate = tx
        .query(
            "WITH eligible AS MATERIALIZED (
                SELECT member.id, member.last_assigned_at, preference.exact
                FROM firm_user AS member
                JOIN firms AS firm ON firm.id = member.firm_id AND firm.crm_auto_distribution_enabled
                JOIN profiles AS profile ON profile.id = member.profile_id
                CROSS JOIN LATERAL (
                    SELECT bool_or(area.practice_area = $2) AS exact
                    FROM firm_user_practice_areas AS area
                    WHERE area.firm_id = member.firm_id AND area.firm_user_id = member.id
                      AND area.practice_area IN ($2, 'outro')
                ) AS preference
                WHERE member.firm_id = $1 AND member.active AND preference.exact IS NOT NULL
                  AND profile.name IN ('Administrator', 'AutonomousLawyer')
                ORDER BY member.id
                FOR UPDATE OF member
            )
            SELECT eligible.id,
                (SELECT count(*) FROM opportunities AS opportunity
                 WHERE opportunity.firm_id = $1 AND opportunity.responsible_member_id = eligible.id
                   AND opportunity.status = 'open') AS score,
                count(*) OVER (PARTITION BY eligible.exact) AS candidate_count
            FROM eligible
            ORDER BY eligible.exact DESC, score, eligible.last_assigned_at NULLS FIRST, eligible.id
            LIMIT 1",
        )
        .bind(firm_id)
        .bind(practice_area)
        .select_as::<DistributionCandidate>()
        .await?;
    Ok(candidate.into_iter().next())
}

async fn record_auto_assignment(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    opportunity_id: i64,
    actor_user_id: Option<i64>,
    candidate: DistributionCandidate,
) -> laravel::Result<()> {
    let member_id = candidate.id;
    tx.query("UPDATE firm_user SET last_assigned_at = clock_timestamp() WHERE firm_id = $1 AND id = $2")
        .bind(firm_id)
        .bind(member_id)
        .update()
        .await?;
    record_activity(
        Some(firm_id),
        actor_user_id,
        "opportunity.auto_assigned",
        Some("Opportunity"),
        Some(opportunity_id),
        json!({
            "firm_user_id": member_id,
            "opportunity_id": opportunity_id,
            "candidate_count": candidate.candidate_count,
            "score": candidate.score,
        }),
    )
    .await?;
    Ok(())
}

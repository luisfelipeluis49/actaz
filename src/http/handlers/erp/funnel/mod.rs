use laravel::auth::Authenticated;
use laravel::db::{self, query};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;
use crate::models::contact::can_perform_legal_triage;
use crate::models::funnel_stage::FunnelStagePolicy;
use crate::models::opportunity::OpportunityPolicy;
use crate::services::funnel_board::{BOARD, RECENT_OUTCOME_DAYS, board_cards, board_stages};

mod assistant;
mod opportunities;

use assistant::set_assistant;
pub(super) use assistant::{assistant_options, contact_opportunities};
use opportunities::{move_card, store, update};

pub fn routes(route: &mut Router) {
    route.get(BOARD, index);
    route.put("/erp/crm/oportunidades/{id}/assistente", set_assistant);
    route.patch("/erp/crm/funil/oportunidades/{id}/etapa", move_card);
    route.patch("/erp/crm/funil/oportunidades/{id}", update);
    route.post("/erp/crm/contacts/{id}/opportunities", store);
    super::funnel_stages::routes(route);
    super::opportunity_conflicts::routes(route);
    super::frequent_parties::routes(route);
}

#[derive(db::FromRow, Serialize)]
struct OlderOutcomes {
    stage_id: i64,
    practice_area: String,
    responsible_member_id: Option<i64>,
    count: i64,
}

#[derive(db::FromRow, Serialize)]
pub(super) struct EligibleMember {
    id: i64,
    name: String,
}

pub(super) async fn eligible_members(firm_id: i64) -> laravel::Result<Vec<EligibleMember>> {
    query!(
        "SELECT member.id, users.name FROM firm_user AS member
            JOIN profiles ON profiles.id = member.profile_id
            JOIN users ON users.id = member.user_id
            WHERE member.firm_id = {firm_id} AND member.active
                AND profiles.name IN ('Administrator', 'AutonomousLawyer')
            ORDER BY users.name, member.id"
    )
    .select_as::<EligibleMember>()
    .await
}

async fn older_outcomes(firm_id: i64) -> laravel::Result<Vec<OlderOutcomes>> {
    // Grouped by the board's filters so the browser can apply them to these counts too.
    query!(
        "SELECT stage_id, practice_area, responsible_member_id, count(*) AS count
            FROM opportunities
            WHERE firm_id = {firm_id} AND status <> 'open'
                AND COALESCE(won_at, lost_at) < now() - make_interval(days => {RECENT_OUTCOME_DAYS}::int)
            GROUP BY stage_id, practice_area, responsible_member_id
            ORDER BY stage_id, practice_area, responsible_member_id NULLS FIRST"
    )
    .select_as::<OlderOutcomes>()
    .await
}

async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    user.authorize(OpportunityPolicy::view_any, firm_id).await?;
    let stages = board_stages(firm_id).await?;
    let opportunities = board_cards(firm_id).await?;
    let older_outcomes = older_outcomes(firm_id).await?;
    let can_perform_legal_triage = can_perform_legal_triage(&ctx).await?;
    Ok(inertia::render(
        "Erp/Crm/Funnel",
        props! {
            firm => ctx.firm,
            stages => stages,
            opportunities => opportunities,
            older_outcomes => older_outcomes,
            recent_outcome_days => RECENT_OUTCOME_DAYS,
            members => eligible_members(firm_id).await?,
            can_manage_conflicts => OpportunityPolicy::manage_conflicts(&user, firm_id).await,
            can_move => ctx.membership.supervision_kind.is_none() && OpportunityPolicy::manage(&user, firm_id).await,
            assistant_member_id => ctx.membership.id,
            can_perform_legal_triage => can_perform_legal_triage,
            can_manage_stages => FunnelStagePolicy::manage(&user, firm_id).await,
            can_manage_proposal_settings => crate::models::proposal_template::ProposalTemplatePolicy::manage(&user, firm_id).await,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

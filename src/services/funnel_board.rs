//! The CRM funnel board: its columns, its cards, and the board in numbers. The board page and the assistant use it.

use laravel::db::{self, col};
use laravel::time::civil;
use serde::Serialize;

use crate::models::funnel_stage::FunnelStage;
use crate::support::pseudonym::readable_name;

pub const BOARD: &str = "/erp/crm/funil";

#[derive(db::FromRow, Serialize)]
pub struct Card {
    id: i64,
    contact_id: i64,
    contact_name: String,
    title: String,
    stage_id: i64,
    practice_area: String,
    assistant_membership_id: Option<i64>,
    responsible_member_id: Option<i64>,
    responsible_name: Option<String>,
    age_days: i32,
    /// Earliest open follow-up (#36), and whether one is already due; no N+1, one subquery per card in the query.
    next_follow_up_on: Option<civil::Date>,
    follow_up_due: bool,
    required_checklist_pending_count: i64,
}

/// Won and lost columns show outcomes from this many days back.
pub const RECENT_OUTCOME_DAYS: i32 = 90;

pub async fn board_stages(firm_id: i64) -> laravel::Result<Vec<FunnelStage>> {
    FunnelStage::query()
        .filter(FunnelStage::firm_id.eq(firm_id))
        .order_by(db::raw!("CASE kind WHEN 'open' THEN 0 WHEN 'won' THEN 1 ELSE 2 END").asc())
        .order_by(FunnelStage::position.asc())
        .get()
        .await
}

/// Computed card columns: age, next follow-up, whether one is due, and pending required checklist items.
fn card_selections() -> [db::Selection; 4] {
    [
        // Card age counts calendar days in the firm's time zone (AGENTS.md §1).
        db::raw!(
            "((now() AT TIME ZONE 'America/Sao_Paulo')::date
              - (opportunity.created_at AT TIME ZONE 'America/Sao_Paulo')::date)::int"
        )
        .alias("age_days"),
        db::raw!(
            "(SELECT min(follow_up.due_on) FROM follow_ups AS follow_up
                  WHERE follow_up.firm_id = opportunity.firm_id AND follow_up.opportunity_id = opportunity.id
                    AND follow_up.status IN ('pending', 'due'))"
        )
        .alias("next_follow_up_on"),
        db::raw!(
            "EXISTS (SELECT 1 FROM follow_ups AS follow_up
                  WHERE follow_up.firm_id = opportunity.firm_id AND follow_up.opportunity_id = opportunity.id
                    AND follow_up.status = 'due')"
        )
        .alias("follow_up_due"),
        db::raw!(
            "(SELECT count(*) FROM intake_checklists AS checklist
                   JOIN intake_checklist_items AS item
                     ON item.firm_id = checklist.firm_id AND item.checklist_id = checklist.id
                  WHERE checklist.firm_id = opportunity.firm_id AND checklist.opportunity_id = opportunity.id
                    AND item.required AND item.status = 'pendente')"
        )
        .alias("required_checklist_pending_count"),
    ]
}

pub async fn board_cards(firm_id: i64) -> laravel::Result<Vec<Card>> {
    let mut cards = card_rows(firm_id).await?;
    for card in &mut cards {
        card.responsible_name = card.responsible_name.as_deref().map(readable_name);
    }
    Ok(cards)
}

async fn card_rows(firm_id: i64) -> laravel::Result<Vec<Card>> {
    db::table("opportunities as opportunity")
        .join(
            "contacts as contact",
            col("contact.firm_id").eq(col("opportunity.firm_id")) & col("contact.id").eq(col("opportunity.contact_id")),
        )
        .left_join(
            "firm_user as member",
            col("member.firm_id").eq(col("opportunity.firm_id"))
                & col("member.id").eq(col("opportunity.responsible_member_id")),
        )
        .left_join("users as responsible", col("responsible.id").eq(col("member.user_id")))
        .filter(col("opportunity.firm_id").eq(firm_id))
        // Won and lost columns keep only recent outcomes; older ones are counted below.
        .filter(db::raw!(
            "opportunity.status = 'open'
             OR COALESCE(opportunity.won_at, opportunity.lost_at) >= now() - make_interval(days => {RECENT_OUTCOME_DAYS}::int)"
        ))
        .select([
            "opportunity.id",
            "opportunity.contact_id",
            "contact.name as contact_name",
            "opportunity.title",
            "opportunity.stage_id",
            "opportunity.practice_area",
            "opportunity.responsible_member_id",
            "opportunity.assistant_membership_id",
            "responsible.name as responsible_name",
        ])
        .add_select(card_selections())
        .order_by(col("opportunity.created_at").desc())
        .order_by(col("opportunity.id").desc())
        .get::<Card>()
        .await
}

/// A column of the board in numbers.
pub struct StageTotals {
    pub name: String,
    /// `open`, `won` or `lost`.
    pub kind: String,
    pub cards: usize,
    pub follow_ups_due: usize,
}

/// The board's columns, each with how many cards it shows and how many of them have a follow-up due.
pub async fn stage_totals(firm_id: i64) -> laravel::Result<Vec<StageTotals>> {
    let cards = board_cards(firm_id).await?;
    let stages = board_stages(firm_id).await?;
    let totals = stages.into_iter().map(|stage| {
        let on_stage: Vec<&Card> = cards.iter().filter(|card| card.stage_id == stage.id).collect();
        StageTotals {
            name: stage.name,
            kind: stage.kind,
            cards: on_stage.len(),
            follow_ups_due: on_stage.iter().filter(|card| card.follow_up_due).count(),
        }
    });
    Ok(totals.collect())
}

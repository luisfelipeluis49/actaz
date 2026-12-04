use laravel::auth::Authenticated;
use laravel::db::{self, col, query};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil;
use serde::Serialize;
use serde_json::json;

use super::contacts::{can_perform_legal_triage, find_contact};
use super::intake_checklists;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::funnel_stage::{FunnelStage, FunnelStagePolicy};
use crate::models::opportunity::{LOSS_REASONS, OpportunityPolicy, PRACTICE_AREAS};
use crate::models::{User, record_activity};
use crate::services::crm_conflicts;
use crate::services::crm_funnel::{self, field_error, find_opportunity, find_stage, lock_funnel};

pub const BOARD: &str = "/erp/crm/funil";

pub fn routes(route: &mut Router) {
    route.get(BOARD, index);
    route.put("/erp/crm/oportunidades/{id}/assistente", set_assistant);
    route.patch("/erp/crm/funil/oportunidades/{id}/etapa", move_card);
    route.patch("/erp/crm/funil/oportunidades/{id}", update);
    route.post("/erp/crm/contacts/{id}/opportunities", store);
    super::funnel_stages::routes(route);
    super::opportunity_conflicts::routes(route);
}

#[derive(db::FromRow, Serialize)]
struct Card {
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
const RECENT_OUTCOME_DAYS: i32 = 90;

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

async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    user.authorize(OpportunityPolicy::view_any, firm_id).await?;
    let stages = FunnelStage::query()
        .filter(FunnelStage::firm_id.eq(firm_id))
        .order_by(db::raw!("CASE kind WHEN 'open' THEN 0 WHEN 'won' THEN 1 ELSE 2 END").asc())
        .order_by(FunnelStage::position.asc())
        .get()
        .await?;
    let opportunities = db::table("opportunities as opportunity")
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
        // Card age counts calendar days in the firm's time zone (AGENTS.md §1).
        .add_select((db::raw!(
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
        ))
        .order_by(col("opportunity.created_at").desc())
        .order_by(col("opportunity.id").desc())
        .get::<Card>()
        .await?;

    // Grouped by the board's filters so the browser can apply them to these counts too.
    let older_outcomes = query!(
        "SELECT stage_id, practice_area, responsible_member_id, count(*) AS count
            FROM opportunities
            WHERE firm_id = {firm_id} AND status <> 'open'
                AND COALESCE(won_at, lost_at) < now() - make_interval(days => {RECENT_OUTCOME_DAYS}::int)
            GROUP BY stage_id, practice_area, responsible_member_id
            ORDER BY stage_id, practice_area, responsible_member_id NULLS FIRST"
    )
    .select_as::<OlderOutcomes>()
    .await?;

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

#[laravel::input]
#[validate(authenticated)]
struct MoveInput {
    stage_id: i64,
    loss_reason: Option<String>,
}

async fn move_card(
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
                Some(super::opportunity_conflicts::json_response(StatusCode::CONFLICT, body)),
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
    async fn validate_fields(&self, tx: &mut db::AnyTransaction<'_>, firm_id: i64) -> laravel::Result<()> {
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

async fn store(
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

async fn update(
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

#[laravel::input]
#[validate(authenticated)]
struct AssistantInput {
    assistant_membership_id: Option<i64>,
}

async fn set_assistant(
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
        let assistant = if let Some(member_id) = input.assistant_membership_id {
            Some(
                tx.query("SELECT * FROM firm_user WHERE firm_id = $1 AND id = $2 FOR SHARE")
                    .bind(firm_id)
                    .bind(member_id)
                    .select_one_as::<crate::models::FirmUser>()
                    .await?
                    .ok_or_else(|| laravel::abort(404))?,
            )
        } else {
            None
        };
        let _: AssistantInput = request.validate().await?;
        let opportunity = crm_funnel::lock_opportunity(firm_id, id).await?;
        user.authorize(OpportunityPolicy::set_assistant, &opportunity).await?;
        if assistant.is_some_and(|member| {
            !member.active
                || member.removed_at.is_some()
                || member.supervision_kind.is_none()
                || member.supervisor_membership_id.is_none()
                || member.supervisor_membership_id != opportunity.responsible_member_id
        }) {
            return Err(field_error(
                "assistant_membership_id",
                "Selecione um membro ativo supervisionado pelo responsável.",
            ));
        }

        let assistant_membership_id = input.assistant_membership_id;
        query!(
            "UPDATE opportunities SET assistant_membership_id = {assistant_membership_id}, updated_at = now()
                WHERE firm_id = {firm_id} AND id = {id}"
        )
        .update()
        .await?;
        record_activity(
            Some(firm_id),
            Some(user.id),
            "opportunity.assistant_set",
            Some("Opportunity"),
            Some(id),
            json!({"opportunity_id": id, "assistant_membership_id": assistant_membership_id}),
        )
        .await?;
        Ok::<_, laravel::Error>(opportunity.contact_id)
    })
    .await?;
    Ok(Redirect::to(format!("/erp/crm/contacts/{contact_id}")))
}

pub(super) async fn contact_opportunities(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ContactOpportunity>> {
    query!(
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
    .await
}

#[derive(db::FromRow, Serialize)]
pub(super) struct ContactOpportunity {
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
pub(super) struct AssistantOption {
    id: i64,
    name: String,
    supervisor_membership_id: i64,
}

pub(super) async fn assistant_options(user: &User, firm_id: i64) -> laravel::Result<Option<Vec<AssistantOption>>> {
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

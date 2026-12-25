use laravel::auth::Authenticated;
use laravel::db::{self, query};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::funnel_stage::{FunnelStage, FunnelStagePolicy};
use crate::models::opportunity::Opportunity;
use crate::models::{User, record_activity};
use crate::services::crm_funnel::{field_error, find_stage, lock_funnel};
use crate::services::funnel_board::BOARD;

pub(super) fn routes(route: &mut Router) {
    route.post("/erp/crm/funil/etapas", store);
    route.patch("/erp/crm/funil/etapas/{id}", update);
    route.patch("/erp/crm/funil/etapas/{id}/posicao", reorder);
    route.delete("/erp/crm/funil/etapas/{id}", destroy);
}

#[laravel::input]
#[validate(authenticated)]
struct StageName {
    #[validate(required.message("Informe o nome da etapa."), max_length(80).message("Use até :max caracteres."))]
    name: String,
}

#[laravel::input]
#[validate(authenticated)]
struct StagePosition {
    #[validate(one_of(["earlier", "later"]).message("Escolha uma direção válida."))]
    direction: String,
}

/// Stage names are firm data, not personal data, but ids and positions are enough for the audit trail.
async fn log_stage(firm_id: i64, user_id: i64, action: &str, stage_id: i64, metadata: Value) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(user_id),
        action,
        Some("FunnelStage"),
        Some(stage_id),
        metadata,
    )
    .await?;
    Ok(())
}

/// Names are unique per firm regardless of case and accents (`funnel_stage_name_key`).
async fn ensure_unique_name(firm_id: i64, name: &str, except_id: Option<i64>) -> laravel::Result<()> {
    let taken = query!(
        "SELECT EXISTS (
            SELECT 1 FROM funnel_stages
            WHERE firm_id = {firm_id} AND funnel_stage_name_key(name) = funnel_stage_name_key({name})
                AND id IS DISTINCT FROM {except_id}
        )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    if taken {
        return Err(field_error("name", "Já existe uma etapa com este nome."));
    }
    Ok(())
}

async fn store(Authenticated(user): Authenticated<User>, Valid(input): Valid<StageName>) -> laravel::Result<Redirect> {
    let firm_id = FirmContext::resolve_for_user(&user).await?.firm.id;
    user.authorize(FunnelStagePolicy::manage, firm_id).await?;
    db::transaction(async |tx| {
        lock_funnel(tx, firm_id).await?;
        let name = input.name.trim();
        ensure_unique_name(firm_id, name, None).await?;
        let created = query!(
            "INSERT INTO funnel_stages (firm_id, name, position, kind)
                SELECT {firm_id}, {name}, COALESCE(MAX(position), -1) + 1, 'open'
                FROM funnel_stages WHERE firm_id = {firm_id} AND kind = 'open'
                RETURNING id, position"
        )
        .select_as::<CreatedStage>()
        .await?
        .pop()
        .ok_or_else(|| laravel::abort(500))?;
        log_stage(
            firm_id,
            user.id,
            "funnel_stage.created",
            created.id,
            json!({ "position": created.position }),
        )
        .await
    })
    .await?;
    Ok(Redirect::to(BOARD))
}

#[derive(db::FromRow)]
struct CreatedStage {
    id: i64,
    position: i32,
}

async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let firm_id = FirmContext::resolve_for_user(&user).await?.firm.id;
    db::transaction(async |tx| {
        lock_funnel(tx, firm_id).await?;
        find_stage(firm_id, id).await?;
        user.authorize(FunnelStagePolicy::manage, firm_id).await?;
        let input: StageName = request.validate().await?;
        let name = input.name.trim();
        ensure_unique_name(firm_id, name, Some(id)).await?;
        query!("UPDATE funnel_stages SET name = {name} WHERE firm_id = {firm_id} AND id = {id}")
            .update()
            .await?;
        log_stage(firm_id, user.id, "funnel_stage.renamed", id, json!({})).await
    })
    .await?;
    Ok(Redirect::to(BOARD))
}

/// The adjacent open stage on the requested side of `stage`, if there is one.
async fn find_neighbor(firm_id: i64, stage: &FunnelStage, earlier: bool) -> laravel::Result<Option<FunnelStage>> {
    let open = FunnelStage::firm_id.eq(firm_id) & FunnelStage::kind.eq("open");
    let neighbor = if earlier {
        FunnelStage::query()
            .filter(open & FunnelStage::position.lt(stage.position))
            .order_by(FunnelStage::position.desc())
    } else {
        FunnelStage::query()
            .filter(open & FunnelStage::position.gt(stage.position))
            .order_by(FunnelStage::position.asc())
    }
    .first()
    .await?;
    Ok(neighbor)
}

async fn reorder(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let firm_id = FirmContext::resolve_for_user(&user).await?.firm.id;
    db::transaction(async |tx| {
        lock_funnel(tx, firm_id).await?;
        let stage = find_stage(firm_id, id).await?;
        user.authorize(FunnelStagePolicy::manage, firm_id).await?;
        let input: StagePosition = request.validate().await?;
        if stage.kind != "open" {
            return Err(field_error("direction", "Altere a ordem apenas das etapas em aberto."));
        }
        let neighbor = find_neighbor(firm_id, &stage, input.direction == "earlier").await?;
        if let Some(neighbor) = neighbor {
            query!("UPDATE funnel_stages SET position = CASE WHEN id = {id} THEN {neighbor.position} ELSE {stage.position} END
                    WHERE firm_id = {firm_id} AND id IN ({id}, {neighbor.id})")
                .update()
                .await?;
            log_stage(
                firm_id,
                user.id,
                "funnel_stage.reordered",
                id,
                json!({
                    "from_position": stage.position,
                    "to_position": neighbor.position,
                    "swapped_with_stage_id": neighbor.id,
                }),
            )
            .await?;
        }
        Ok(())
    })
    .await?;
    Ok(Redirect::to(BOARD))
}

/// Only open stages can go, and only once their opportunities have moved and another open stage remains.
async fn ensure_removable(firm_id: i64, id: i64, stage: &FunnelStage) -> laravel::Result<()> {
    if stage.kind != "open" {
        return Err(field_error(
            "stage",
            "As etapas de ganho e perda não podem ser removidas.",
        ));
    }
    if Opportunity::query()
        .filter(Opportunity::firm_id.eq(firm_id) & Opportunity::stage_id.eq(id))
        .exists()
        .await?
    {
        return Err(field_error(
            "stage",
            "Mova as oportunidades desta etapa antes de removê-la.",
        ));
    }
    if !FunnelStage::query()
        .filter(FunnelStage::firm_id.eq(firm_id) & FunnelStage::kind.eq("open") & FunnelStage::id.ne(id))
        .exists()
        .await?
    {
        return Err(field_error(
            "stage",
            "Mantenha ao menos uma etapa em aberto para novos atendimentos.",
        ));
    }
    Ok(())
}

async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let firm_id = FirmContext::resolve_for_user(&user).await?.firm.id;
    db::transaction(async |tx| {
        lock_funnel(tx, firm_id).await?;
        let stage = find_stage(firm_id, id).await?;
        user.authorize(FunnelStagePolicy::manage, firm_id).await?;
        ensure_removable(firm_id, id, &stage).await?;
        query!("DELETE FROM funnel_stages WHERE firm_id = {firm_id} AND id = {id}")
            .delete()
            .await?;
        log_stage(
            firm_id,
            user.id,
            "funnel_stage.removed",
            id,
            json!({ "position": stage.position }),
        )
        .await
    })
    .await?;
    Ok(Redirect::to(BOARD))
}

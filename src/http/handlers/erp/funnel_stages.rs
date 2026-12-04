use laravel::auth::Authenticated;
use laravel::db::{self, query};
use laravel::prelude::*;

use super::funnel::BOARD;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;
use crate::models::funnel_stage::{FunnelStage, FunnelStagePolicy};
use crate::models::opportunity::Opportunity;
use crate::services::crm_funnel::{field_error, find_stage, lock_funnel};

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
    #[validate(one_of("earlier", "later").message("Escolha uma direção válida."))]
    direction: String,
}

async fn store(Authenticated(user): Authenticated<User>, Valid(input): Valid<StageName>) -> laravel::Result<Redirect> {
    let firm_id = FirmContext::resolve_for_user(&user).await?.firm.id;
    user.authorize(FunnelStagePolicy::manage, firm_id).await?;
    db::transaction(async |tx| {
        lock_funnel(tx, firm_id).await?;
        let name = input.name.trim();
        query!(
            "INSERT INTO funnel_stages (firm_id, name, position, kind)
                SELECT {firm_id}, {name}, COALESCE(MAX(position), -1) + 1, 'open'
                FROM funnel_stages WHERE firm_id = {firm_id} AND kind = 'open'"
        )
        .statement()
        .await?;
        Ok::<_, laravel::Error>(())
    })
    .await?;
    Ok(Redirect::to(BOARD))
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
        query!("UPDATE funnel_stages SET name = {name} WHERE firm_id = {firm_id} AND id = {id}")
            .update()
            .await?;
        Ok::<_, laravel::Error>(())
    })
    .await?;
    Ok(Redirect::to(BOARD))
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
        let open = FunnelStage::firm_id.eq(firm_id) & FunnelStage::kind.eq("open");
        let neighbor = if input.direction == "earlier" {
            FunnelStage::query().filter(open & FunnelStage::position.lt(stage.position)).order_by(FunnelStage::position.desc())
        } else {
            FunnelStage::query().filter(open & FunnelStage::position.gt(stage.position)).order_by(FunnelStage::position.asc())
        }.first().await?;

        if let Some(neighbor) = neighbor {
            query!("UPDATE funnel_stages SET position = CASE WHEN id = {id} THEN {neighbor.position} ELSE {stage.position} END
                    WHERE firm_id = {firm_id} AND id IN ({id}, {neighbor.id})")
                .update()
                .await?;
        }
        Ok(())
    })
    .await?;
    Ok(Redirect::to(BOARD))
}

async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let firm_id = FirmContext::resolve_for_user(&user).await?.firm.id;
    db::transaction(async |tx| {
        lock_funnel(tx, firm_id).await?;
        let stage = find_stage(firm_id, id).await?;
        user.authorize(FunnelStagePolicy::manage, firm_id).await?;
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
        query!("DELETE FROM funnel_stages WHERE firm_id = {firm_id} AND id = {id}")
            .delete()
            .await?;
        Ok(())
    })
    .await?;
    Ok(Redirect::to(BOARD))
}

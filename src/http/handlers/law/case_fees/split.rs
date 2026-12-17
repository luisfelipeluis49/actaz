use super::*;

pub(super) async fn update_member_vinculo(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage_distribution, ctx.firm.id).await?;
    let firm_id = ctx.firm.id;
    db::query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND id={id} AND active")
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    let input: VinculoInput = request.parse()?;
    case_fees::update_member_vinculo(ctx.firm.id, id, &input.vinculo, user.id).await?;
    Ok(Redirect::to("/erp/financeiro/honorarios-sucumbencia/rateios").with("status", "Vínculo atualizado."))
}

pub(super) async fn create_split_agreement(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    user.authorize(FirmUserPolicy::manage_distribution, ctx.firm.id).await?;
    let targets: SplitTargets = request.parse()?;
    let firm_id = ctx.firm.id;
    db::query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND id={targets.member_id} AND active")
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    let input: SplitInput = request.parse()?;
    let member = FirmUser::active_in_firm(user.id, ctx.firm.id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    case_fees::create_split_agreement(
        ctx.firm.id,
        case_fees::NewSplitAgreement {
            member_id: input.member_id,
            firm_bps: input.firm_bps,
            lawyer_bps: input.lawyer_bps,
            signed_reference: &input.signed_reference,
            valid_from: &input.valid_from,
            valid_until: input.valid_until.as_deref(),
            membership_id: member.id,
            actor_id: user.id,
        },
    )
    .await?;
    Ok(Redirect::to("/erp/financeiro/honorarios-sucumbencia/rateios").with("status", "Acordo de rateio registrado."))
}

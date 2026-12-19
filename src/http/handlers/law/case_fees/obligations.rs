use super::*;

async fn ensure_reciprocal_targets(firm_id: i64, targets: &ReciprocalTargets) -> laravel::Result<Option<i64>> {
    ensure_contact(firm_id, targets.opposing_contact_id).await?;
    let responsible_membership_id = targets.responsible_membership_id.as_ref().and_then(value_id);
    if let Some(membership_id) = responsible_membership_id {
        ensure_membership(firm_id, membership_id).await?;
    }
    Ok(responsible_membership_id)
}

pub(super) async fn create_reciprocal(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (ctx, _) = finance_case(&user, case_id).await?;
    let targets: ReciprocalTargets = request.parse()?;
    let responsible_membership_id = ensure_reciprocal_targets(ctx.firm.id, &targets).await?;
    let input: ReciprocalInput = request.parse()?;
    let member = active_member(&user, ctx.firm.id).await?;
    let to_firm = positive_cents(
        &input.amount_to_firm_brl,
        "amount_to_firm_brl",
        "Informe o valor devido à sociedade.",
    )?;
    let from_client = positive_cents(
        &input.amount_from_client_brl,
        "amount_from_client_brl",
        "Informe separadamente o valor devido pelo cliente.",
    )?;
    case_fees::create_reciprocal(
        ctx.firm.id,
        case_fees::NewReciprocal {
            case_id,
            opposing_contact_id: input.opposing_contact_id,
            amount_to_firm_cents: to_firm,
            amount_from_client_cents: from_client,
            recorded_on: &input.recorded_on,
            evidence_reference: input.evidence_reference.as_deref(),
            responsible_membership_id: input.responsible_membership_id.or(responsible_membership_id),
            membership_id: member.id,
            actor_id: user.id,
        },
    )
    .await?;
    Ok(Redirect::to(case_fees_path(case_id)).with(
        "status",
        "Sucumbência recíproca registrada em dois itens independentes.",
    ))
}

pub(super) async fn create_destaque(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (ctx, _) = finance_case(&user, case_id).await?;
    let targets: DestaqueTargets = request.parse()?;
    let firm_id = ctx.firm.id;
    db::query!("SELECT id FROM case_fee_agreements WHERE firm_id={firm_id} AND legal_case_id={case_id} AND id={targets.agreement_id}")
        .select_as::<(i64,)>().await?.first().ok_or_else(||laravel::abort(404))?;
    db::query!(
        "SELECT id FROM case_fee_events WHERE firm_id={firm_id} AND legal_case_id={case_id} AND id={targets.event_id}"
    )
    .select_as::<(i64,)>()
    .await?
    .first()
    .ok_or_else(|| laravel::abort(404))?;
    let input: DestaqueInput = request.parse()?;
    let member = active_member(&user, ctx.firm.id).await?;
    case_fees::create_destaque_request(
        ctx.firm.id,
        case_id,
        input.agreement_id,
        input.event_id,
        &input.lifting_reference,
        member.id,
        user.id,
    )
    .await?;
    Ok(Redirect::to(case_fees_path(case_id)).with("status", "Pedido de destaque criado como rascunho."))
}

pub(super) async fn ready_destaque(
    Authenticated(user): Authenticated<User>,
    Params((case_id, request_id)): Params<(i64, i64)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (ctx, _) = finance_case(&user, case_id).await?;
    if !case_fees::destaque_requests(ctx.firm.id, case_id)
        .await?
        .iter()
        .any(|request| request.id == request_id)
    {
        return Err(laravel::abort(404));
    }
    let input: DestaqueReadyInput = request.parse()?;
    let warnings = case_fees::ready_destaque_request(
        ctx.firm.id,
        request_id,
        input.confirm_ended_mandate.unwrap_or(false),
        user.id,
    )
    .await?;
    let status = match (warnings.ended_mandate, warnings.issuance_already_recorded) {
        (true, true) => {
            "Pedido pronto. O mandato ou o processo está encerrado e há emissão registrada; avalie medida autônoma e protocolo anterior à expedição."
        }
        (true, false) => {
            "Pedido pronto. O mandato ou o processo está encerrado; uma medida autônoma pode ser necessária."
        }
        (false, true) => "Pedido pronto. Já há emissão registrada para este evento.",
        (false, false) => "Pedido pronto para protocolo.",
    };
    Ok(Redirect::to(case_fees_path(case_id)).with("status", status))
}

pub(super) async fn protocolar_destaque(
    Authenticated(user): Authenticated<User>,
    Params((case_id, request_id)): Params<(i64, i64)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (ctx, _) = finance_case(&user, case_id).await?;
    if !case_fees::destaque_requests(ctx.firm.id, case_id)
        .await?
        .iter()
        .any(|request| request.id == request_id)
    {
        return Err(laravel::abort(404));
    }
    let input: DestaqueProtocolInput = request.parse()?;
    let warnings = case_fees::protocolar_destaque_request(
        ctx.firm.id,
        request_id,
        input.confirm_ended_mandate.unwrap_or(false),
        input.confirm_issuance_already_recorded.unwrap_or(false),
        user.id,
    )
    .await?;
    let status = match (warnings.ended_mandate, warnings.issuance_already_recorded) {
        (true, true) => "Protocolo registrado após confirmar mandato encerrado e emissão; avalie medidas autônomas.",
        (true, false) => {
            "Protocolo registrado após confirmar o encerramento do mandato ou do processo; avalie medida autônoma."
        }
        (false, true) => "Protocolo registrado após confirmar a emissão já ocorrida.",
        (false, false) => "Protocolo do pedido registrado.",
    };
    Ok(Redirect::to(case_fees_path(case_id)).with("status", status))
}

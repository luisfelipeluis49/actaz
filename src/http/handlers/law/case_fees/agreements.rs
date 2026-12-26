use super::*;

fn optional_cents(value: Option<&str>, field: &str) -> laravel::Result<Option<i64>> {
    value
        .map(|v| finance::parse_brl_cents(v).ok_or_else(|| field_error(field, "Informe um valor em reais válido.")))
        .transpose()
}

pub(super) async fn create_agreement(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (ctx, legal_case) = finance_case(&user, case_id).await?;
    let targets: AgreementTargets = request.parse()?;
    if let Some(hourly_config_id) = targets.hourly_config_id.as_ref().and_then(value_id) {
        ensure_hourly_config(ctx.firm.id, case_id, hourly_config_id).await?;
    }
    let input: AgreementInput = request.parse()?;
    let member = active_member(&user, ctx.firm.id).await?;
    let amount = optional_cents(input.amount_brl.as_deref(), "amount_brl")?;
    let minimum = optional_cents(input.minimum_brl.as_deref(), "minimum_brl")?;
    case_fees::create_agreement(
        ctx.firm.id,
        case_fees::NewAgreement {
            case_id,
            client_contact_id: legal_case.contact_id,
            fee_kind: &input.fee_kind,
            amount_cents: amount,
            success_bps: input.success_bps,
            minimum_cents: minimum,
            hourly_config_id: input.hourly_config_id,
            contract_reference: input.contract_reference.as_deref(),
            contract_reference_date: input.contract_reference_date.as_deref(),
            contract_filed_on: input.contract_filed_on.as_deref(),
            retention_clause: input.retention_clause.as_deref(),
            effective_on: &input.effective_on,
            previous_fee: case_fees::PreviousFee {
                adds: input.previous_fee.as_deref().and_then(answers::adds),
                replaced: input.replaced_versions.as_deref().unwrap_or_default(),
            },
            membership_id: member.id,
            actor_id: user.id,
        },
    )
    .await?;
    Ok(Redirect::to(case_fees_path(case_id)).with("status", "Acordo de honorários salvo como nova versão."))
}

async fn ensure_event_targets(firm_id: i64, case_id: i64, targets: &FeeEventTargets) -> laravel::Result<()> {
    if let Some(agreement_id) = targets.agreement_id {
        ensure_agreement(firm_id, case_id, agreement_id).await?;
    }
    if let Some(contact_id) = targets.opposing_contact_id {
        ensure_contact(firm_id, contact_id).await?;
    }
    if let Some(membership_id) = targets.responsible_membership_id {
        ensure_membership(firm_id, membership_id).await?;
    }
    Ok(())
}

pub(super) async fn create_event(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (ctx, legal_case) = finance_case(&user, case_id).await?;
    let targets: FeeEventTargets = request.parse()?;
    ensure_event_targets(ctx.firm.id, case_id, &targets).await?;
    let input: FeeEventInput = request.parse()?;
    let member = active_member(&user, ctx.firm.id).await?;
    let amount = positive_cents(&input.amount_brl, "amount_brl", "Informe um valor positivo.")?;
    case_fees::create_event(
        ctx.firm.id,
        case_fees::NewFeeEvent {
            case_id,
            agreement_id: input.agreement_id,
            kind: &input.kind,
            amount_cents: amount,
            recognition_on: &input.recognition_on,
            fee_target: input.fee_target.as_deref(),
            client_contact_id: if input.kind == "sucumbencia" {
                None
            } else {
                legal_case.contact_id
            },
            opposing_contact_id: input.opposing_contact_id,
            responsible_membership_id: input.responsible_membership_id,
            evidence_reference: input.evidence_reference.as_deref(),
            membership_id: member.id,
            actor_id: user.id,
        },
    )
    .await?;
    Ok(Redirect::to(case_fees_path(case_id)).with("status", "Previsão condicional registrada."))
}

pub(super) async fn transition_event(
    Authenticated(user): Authenticated<User>,
    Params((case_id, event_id)): Params<(i64, i64)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (ctx, _) = finance_case(&user, case_id).await?;
    if !case_fees::events(ctx.firm.id, case_id)
        .await?
        .iter()
        .any(|event| event.id == event_id)
    {
        return Err(laravel::abort(404));
    }
    let input: TransitionInput = request.parse()?;
    if input.stage == "cancelado" {
        user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    }
    let member = active_member(&user, ctx.firm.id).await?;
    case_fees::transition_event(
        ctx.firm.id,
        event_id,
        &input.stage,
        &input.transitioned_on,
        &input.evidence_reference,
        input.cancel_reason.as_deref(),
        member.id,
        user.id,
    )
    .await?;
    Ok(Redirect::to(case_fees_path(case_id)).with("status", "Etapa do honorário atualizada."))
}

pub(super) async fn reclassify_pending_event(
    Authenticated(user): Authenticated<User>,
    Params((case_id, event_id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    let (ctx, _) = finance_case(&user, case_id).await?;
    if !case_fees::events(ctx.firm.id, case_id)
        .await?
        .iter()
        .any(|event| event.id == event_id)
    {
        return Err(laravel::abort(404));
    }
    case_fees::reclassify_paid_pending_event(ctx.firm.id, event_id).await?;
    Ok(Redirect::to(case_fees_path(case_id)).with("status", "Reclassificação registrada."))
}

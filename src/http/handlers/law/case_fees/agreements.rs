use super::*;

pub(super) async fn create_agreement(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
    let targets: AgreementTargets = request.parse()?;
    if let Some(hourly_config_id) = targets.hourly_config_id.as_ref().and_then(value_id) {
        db::query!("SELECT id FROM case_billing_configs WHERE firm_id={ctx.firm.id} AND legal_case_id={case_id} AND id={hourly_config_id}")
            .select_as::<(i64,)>().await?.first().ok_or_else(||laravel::abort(404))?;
    }
    let input: AgreementInput = request.parse()?;
    let member = FirmUser::active_in_firm(user.id, ctx.firm.id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let amount = input
        .amount_brl
        .as_deref()
        .map(|v| {
            finance::parse_brl_cents(v).ok_or_else(|| field_error("amount_brl", "Informe um valor em reais válido."))
        })
        .transpose()?;
    let minimum = input
        .minimum_brl
        .as_deref()
        .map(|v| {
            finance::parse_brl_cents(v).ok_or_else(|| field_error("minimum_brl", "Informe um valor em reais válido."))
        })
        .transpose()?;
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
            membership_id: member.id,
            actor_id: user.id,
        },
    )
    .await?;
    Ok(Redirect::to(case_fees_path(case_id)).with("status", "Acordo de honorários salvo como nova versão."))
}

pub(super) async fn create_event(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
    let targets: FeeEventTargets = request.parse()?;
    let firm_id = ctx.firm.id;
    if let Some(agreement_id) = targets.agreement_id {
        db::query!("SELECT id FROM case_fee_agreements WHERE firm_id={firm_id} AND legal_case_id={case_id} AND id={agreement_id}")
            .select_as::<(i64,)>().await?.first().ok_or_else(||laravel::abort(404))?;
    }
    if let Some(contact_id) = targets.opposing_contact_id {
        db::query!("SELECT id FROM contacts WHERE firm_id={firm_id} AND id={contact_id}")
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
    }
    if let Some(membership_id) = targets.responsible_membership_id {
        db::query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND id={membership_id} AND active")
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
    }
    let input: FeeEventInput = request.parse()?;
    let member = FirmUser::active_in_firm(user.id, ctx.firm.id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let amount = finance::parse_brl_cents(&input.amount_brl)
        .filter(|n| *n > 0)
        .ok_or_else(|| field_error("amount_brl", "Informe um valor positivo."))?;
    case_fees::create_event(
        ctx.firm.id,
        case_fees::NewFeeEvent {
            case_id,
            agreement_id: input.agreement_id,
            kind: &input.kind,
            amount_cents: amount,
            recognition_on: &input.recognition_on,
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
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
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
    let member = FirmUser::active_in_firm(user.id, ctx.firm.id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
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
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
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

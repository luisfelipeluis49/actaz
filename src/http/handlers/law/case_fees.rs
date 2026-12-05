//! Case fee agreement and event routes (#42).
use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::Json;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::Value;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, FirmUser, FirmUserPolicy, LegalCase, LegalCasePolicy, User};
use crate::services::{case_fees, finance};

pub fn routes(route: &mut Router) {
    route.get("/erp/juridico/cases/{id}/honorarios", index);
    route.post("/erp/juridico/cases/{id}/honorarios/acordos", create_agreement);
    route.get(
        "/erp/juridico/cases/{id}/honorarios/acordos/{agreement_id}/historico",
        agreement_history,
    );
    route.post("/erp/juridico/cases/{id}/honorarios/eventos", create_event);
    route.post(
        "/erp/juridico/cases/{id}/honorarios/eventos/{event_id}/transicoes",
        transition_event,
    );
    route.post(
        "/erp/juridico/cases/{id}/honorarios/eventos/{event_id}/reclassificacao",
        reclassify_pending_event,
    );
    route.post(
        "/erp/juridico/cases/{id}/honorarios/sucumbencia-reciproca",
        create_reciprocal,
    );
    route.post("/erp/juridico/cases/{id}/honorarios/destaques", create_destaque);
    route.post(
        "/erp/juridico/cases/{id}/honorarios/destaques/{request_id}/pronto",
        ready_destaque,
    );
    route.post(
        "/erp/juridico/cases/{id}/honorarios/destaques/{request_id}/protocolo",
        protocolar_destaque,
    );
    route.get("/erp/financeiro/honorarios-sucumbencia", sucumbencia_index);
    route.get("/erp/financeiro/honorarios-sucumbencia/rateios", split_agreements_index);
    route.post("/erp/financeiro/honorarios-sucumbencia/rateios", create_split_agreement);
    route.patch(
        "/erp/financeiro/honorarios-sucumbencia/membros/{id}",
        update_member_vinculo,
    );
}

#[laravel::input]
#[validate(authenticated)]
struct AgreementInput {
    fee_kind: String,
    amount_brl: Option<String>,
    success_bps: Option<i32>,
    minimum_brl: Option<String>,
    hourly_config_id: Option<i64>,
    contract_reference: Option<String>,
    contract_reference_date: Option<String>,
    contract_filed_on: Option<String>,
    retention_clause: Option<String>,
    effective_on: String,
}

#[laravel::input]
#[validate(authenticated)]
struct AgreementTargets {
    hourly_config_id: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct FeeEventInput {
    kind: String,
    amount_brl: String,
    agreement_id: Option<i64>,
    opposing_contact_id: Option<i64>,
    responsible_membership_id: Option<i64>,
    recognition_on: String,
    evidence_reference: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
struct FeeEventTargets {
    agreement_id: Option<i64>,
    opposing_contact_id: Option<i64>,
    responsible_membership_id: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
struct TransitionInput {
    stage: String,
    transitioned_on: String,
    evidence_reference: String,
    cancel_reason: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
struct SplitInput {
    member_id: i64,
    firm_bps: i32,
    lawyer_bps: i32,
    signed_reference: String,
    valid_from: String,
    valid_until: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
struct SplitTargets {
    member_id: i64,
}

#[laravel::input]
#[validate(authenticated)]
struct VinculoInput {
    vinculo: String,
}

#[laravel::input]
#[validate(authenticated)]
struct ReciprocalInput {
    opposing_contact_id: i64,
    responsible_membership_id: Option<i64>,
    amount_to_firm_brl: String,
    amount_from_client_brl: String,
    recorded_on: String,
    evidence_reference: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
struct ReciprocalTargets {
    opposing_contact_id: i64,
    responsible_membership_id: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct DestaqueInput {
    agreement_id: i64,
    event_id: i64,
    lifting_reference: String,
}

#[laravel::input]
#[validate(authenticated)]
struct DestaqueTargets {
    agreement_id: i64,
    event_id: i64,
}

#[laravel::input]
#[validate(authenticated)]
struct DestaqueReadyInput {
    confirm_ended_mandate: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
struct DestaqueProtocolInput {
    confirm_ended_mandate: Option<bool>,
    confirm_issuance_already_recorded: Option<bool>,
}

pub async fn index(Authenticated(user): Authenticated<User>, Params(case_id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
    let agreements = case_fees::agreements(ctx.firm.id, case_id).await?;
    let events = case_fees::events(ctx.firm.id, case_id).await?;
    let reciprocal = case_fees::reciprocal_obligations(ctx.firm.id, case_id).await?;
    let destaque_requests = case_fees::destaque_requests(ctx.firm.id, case_id).await?;
    let accounts = finance::accounts(ctx.firm.id).await?;
    let firm_id = ctx.firm.id;
    let members = db::query!(
        "SELECT fu.id,u.name,fu.vinculo FROM firm_user fu JOIN users u ON u.id=fu.user_id
        WHERE fu.firm_id={firm_id} AND fu.active ORDER BY u.name,fu.id"
    )
    .select_as::<(i64, String, String)>()
    .await?
    .into_iter()
    .map(|(id, name, vinculo)| serde_json::json!({"id":id,"name":name,"vinculo":vinculo}))
    .collect::<Vec<_>>();
    let mut event_views = Vec::new();
    for event in events {
        let history = case_fees::transitions(ctx.firm.id, event.id).await?;
        event_views.push(serde_json::json!({"event":event,"history":history}));
    }
    let can_manage = FinancePolicy::manage(&user, ctx.firm.id).await;
    let can_cancel = FinancePolicy::administer_accounts(&user, ctx.firm.id).await;
    Ok(inertia::render(
        "Erp/Law/Cases/Fees",
        props! { firm => ctx.firm,
            legal_case => serde_json::json!({"id":legal_case.id,"title":legal_case.title,"case_number":legal_case.case_number,"is_sealed":legal_case.is_sealed,"status":legal_case.status,"contact_id":legal_case.contact_id}),
            agreements => agreements, events => event_views, reciprocal => reciprocal, destaque_requests => destaque_requests,
            members => members, accounts => accounts, can_manage => can_manage, can_cancel => can_cancel },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_headers([("cache-control", "private, no-store"), ("pragma", "no-cache")]))
}

pub async fn agreement_history(
    Authenticated(user): Authenticated<User>,
    Params((case_id, agreement_id)): Params<(i64, i64)>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
    let agreement = case_fees::agreement(ctx.firm.id, agreement_id).await?;
    if agreement.legal_case_id != case_id {
        return Err(laravel::abort(404));
    }
    let history = case_fees::agreements(ctx.firm.id, case_id).await?;
    Ok(Json(history)
        .with_headers([("cache-control", "private, no-store"), ("pragma", "no-cache")])
        .into_response())
}

async fn create_agreement(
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

async fn create_event(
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

async fn transition_event(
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

async fn reclassify_pending_event(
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

async fn create_reciprocal(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
    let targets: ReciprocalTargets = request.parse()?;
    let firm_id = ctx.firm.id;
    db::query!("SELECT id FROM contacts WHERE firm_id={firm_id} AND id={targets.opposing_contact_id}")
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    let responsible_membership_id = targets.responsible_membership_id.as_ref().and_then(value_id);
    if let Some(membership_id) = responsible_membership_id {
        db::query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND id={membership_id} AND active")
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
    }
    let input: ReciprocalInput = request.parse()?;
    let member = FirmUser::active_in_firm(user.id, ctx.firm.id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let to_firm = finance::parse_brl_cents(&input.amount_to_firm_brl)
        .filter(|v| *v > 0)
        .ok_or_else(|| field_error("amount_to_firm_brl", "Informe o valor devido à sociedade."))?;
    let from_client = finance::parse_brl_cents(&input.amount_from_client_brl)
        .filter(|v| *v > 0)
        .ok_or_else(|| {
            field_error(
                "amount_from_client_brl",
                "Informe separadamente o valor devido pelo cliente.",
            )
        })?;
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

async fn create_destaque(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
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
    let member = FirmUser::active_in_firm(user.id, ctx.firm.id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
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

async fn ready_destaque(
    Authenticated(user): Authenticated<User>,
    Params((case_id, request_id)): Params<(i64, i64)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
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

async fn protocolar_destaque(
    Authenticated(user): Authenticated<User>,
    Params((case_id, request_id)): Params<(i64, i64)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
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

pub async fn sucumbencia_index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    user.authorize(LegalCasePolicy::view_any, ctx.firm.id).await?;
    let rows = case_fees::sucumbencia_summary(ctx.firm.id, user.id).await?;
    let events = case_fees::firm_events(ctx.firm.id, user.id).await?;
    Ok(inertia::render(
        "Erp/Finance/Sucumbencia",
        props! {firm=>ctx.firm,rows=>rows,events=>events},
    )
    .without_ssr()
    .encrypt_history(true)
    .with_headers([("cache-control", "private, no-store")]))
}

pub async fn split_agreements_index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    user.authorize(FirmUserPolicy::manage_distribution, ctx.firm.id).await?;
    let agreements = case_fees::split_agreements(ctx.firm.id).await?;
    let firm_id = ctx.firm.id;
    let members = db::query!(
        "SELECT fu.id,u.name,fu.vinculo FROM firm_user fu JOIN users u ON u.id=fu.user_id
        WHERE fu.firm_id={firm_id} AND fu.active ORDER BY u.name,fu.id"
    )
    .select_as::<(i64, String, String)>()
    .await?
    .into_iter()
    .map(|(id, name, vinculo)| serde_json::json!({"id":id,"name":name,"vinculo":vinculo}))
    .collect::<Vec<_>>();
    Ok(inertia::render(
        "Erp/Finance/SucumbenciaSplits",
        props! {firm=>ctx.firm,agreements=>agreements,members=>members},
    )
    .without_ssr()
    .encrypt_history(true)
    .with_headers([("cache-control", "private, no-store")]))
}

fn value_id(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64(),
        Value::String(value) => value.parse().ok(),
        _ => None,
    }
}

async fn update_member_vinculo(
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

async fn create_split_agreement(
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

fn case_fees_path(case_id: i64) -> String {
    format!("/erp/juridico/cases/{case_id}/honorarios")
}
fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut error = laravel::validation::InvalidInput::new();
    error.add(field, message);
    error.into()
}

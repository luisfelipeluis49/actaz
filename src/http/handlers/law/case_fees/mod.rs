//! Case fee agreement and event routes (#42).
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, FirmUser, FirmUserPolicy, LegalCase, LegalCasePolicy, User};
use crate::services::crm_funnel::field_error;
use crate::services::{case_fees, fee_billing, finance, nfse};
use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::Json;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::Value;

mod agreements;
mod answers;
mod obligations;
mod pages;
mod plan;
mod split;

use agreements::*;
use obligations::*;
pub use pages::*;
use split::*;

pub fn routes(route: &mut Router) {
    route.get("/erp/juridico/cases/{id}/honorarios", index);
    route.post("/erp/juridico/cases/{id}/honorarios/acordos", create_agreement);
    route.put("/erp/juridico/cases/{id}/honorarios/cobranca", plan::save_plan);
    route.get(
        "/erp/juridico/cases/{id}/honorarios/acordos/{agreement_id}/historico",
        agreement_history,
    );
    route.put(
        "/erp/juridico/cases/{id}/honorarios/acordos/{agreement_id}/valor-anterior",
        answers::answer_previous_fee,
    );
    route.post("/erp/juridico/cases/{id}/honorarios/eventos", create_event);
    route.put(
        "/erp/juridico/cases/{id}/honorarios/eventos/{event_id}/referencia",
        answers::set_event_target,
    );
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
    destaque_and_sucumbencia(route);
}

fn destaque_and_sucumbencia(route: &mut Router) {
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
    /// `substitui` or `soma`.
    previous_fee: Option<String>,
    /// With `substitui`, when more than one fee stands: the newest version of each one that it replaces.
    replaced_versions: Option<Vec<i32>>,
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
    /// `mes:<yyyy-mm>`, `parcela:<id>` or `nenhum`.
    fee_target: Option<String>,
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

fn value_id(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64(),
        Value::String(value) => value.parse().ok(),
        _ => None,
    }
}

fn case_fees_path(case_id: i64) -> String {
    format!("/erp/juridico/cases/{case_id}/honorarios")
}

/// The firm context and the visible case, for an actor who may manage finance.
async fn finance_case(user: &User, case_id: i64) -> laravel::Result<(FirmContext, LegalCase)> {
    let ctx = FirmContext::resolve_for_user(user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
    Ok((ctx, legal_case))
}

async fn active_member(user: &User, firm_id: i64) -> laravel::Result<FirmUser> {
    FirmUser::active_in_firm(user.id, firm_id)
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn ensure_hourly_config(firm_id: i64, case_id: i64, id: i64) -> laravel::Result<()> {
    db::query!("SELECT id FROM case_billing_configs WHERE firm_id={firm_id} AND legal_case_id={case_id} AND id={id}")
        .select_as::<(i64,)>()
        .await?
        .first()
        .map(|_| ())
        .ok_or_else(|| laravel::abort(404))
}

async fn ensure_agreement(firm_id: i64, case_id: i64, id: i64) -> laravel::Result<()> {
    db::query!("SELECT id FROM case_fee_agreements WHERE firm_id={firm_id} AND legal_case_id={case_id} AND id={id}")
        .select_as::<(i64,)>()
        .await?
        .first()
        .map(|_| ())
        .ok_or_else(|| laravel::abort(404))
}

async fn ensure_contact(firm_id: i64, id: i64) -> laravel::Result<()> {
    db::query!("SELECT id FROM contacts WHERE firm_id={firm_id} AND id={id}")
        .select_as::<(i64,)>()
        .await?
        .first()
        .map(|_| ())
        .ok_or_else(|| laravel::abort(404))
}

async fn ensure_membership(firm_id: i64, id: i64) -> laravel::Result<()> {
    db::query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND id={id} AND active")
        .select_as::<(i64,)>()
        .await?
        .first()
        .map(|_| ())
        .ok_or_else(|| laravel::abort(404))
}

fn positive_cents(value: &str, field: &str, message: &str) -> laravel::Result<i64> {
    finance::parse_brl_cents(value)
        .filter(|n| *n > 0)
        .ok_or_else(|| field_error(field, message))
}

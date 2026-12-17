//! Case fee agreement and event routes (#42).
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, FirmUser, FirmUserPolicy, LegalCase, LegalCasePolicy, User};
use crate::services::{case_fees, finance};
use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::Json;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::Value;

mod agreements;
mod obligations;
mod pages;
mod split;

use agreements::*;
use obligations::*;
pub use pages::*;
use split::*;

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

fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut error = laravel::validation::InvalidInput::new();
    error.add(field, message);
    error.into()
}

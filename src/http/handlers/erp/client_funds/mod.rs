use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, LegalCase, SealedCaseView, User};
use crate::services::{case_fees, client_funds, crm_funnel::field_error, finance};
use laravel::auth::Authenticated;
use laravel::db::{self, FromRow};
use laravel::http::{Download, Request, Response};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;

mod export;
mod index;
mod receipts;
mod reversals;
mod statement;
mod statement_fee;

use export::*;
use index::*;
use receipts::*;
use reversals::*;
use statement::*;
use statement_fee::*;

const PATH: &str = "/erp/financeiro/valores-de-terceiros";

/// How a case that the person may see is named: by its number, or by its title when it has none yet.
fn case_name(case: &LegalCase) -> String {
    let text = case.text();
    text.case_number.unwrap_or(text.title)
}

pub fn routes(route: &mut Router) {
    route.get(PATH, index);
    route.post("/erp/financeiro/valores-de-terceiros/recebimentos", store_receipt);
    route.post("/erp/financeiro/valores-de-terceiros/autorizacoes", store_authorization);
    route.post(
        "/erp/financeiro/valores-de-terceiros/autorizacoes/{id}/revogar",
        revoke_authorization,
    );
    route.post("/erp/financeiro/valores-de-terceiros/prestacoes", store_statement);
    route.post(
        "/erp/financeiro/valores-de-terceiros/prestacoes/{id}/estornar",
        reverse_statement,
    );
    route.post(
        "/erp/financeiro/valores-de-terceiros/recebimentos/{id}/estornar",
        reverse_receipt,
    );
    route.get("/erp/financeiro/valores-de-terceiros/prestacoes.csv", export_statements);
    route.get("/erp/financeiro/valores-de-terceiros/prestacoes/{id}", show_statement);
    route.put(
        "/erp/financeiro/valores-de-terceiros/prestacoes/{id}/honorario",
        set_statement_fee,
    );
    route.get(
        "/erp/financeiro/valores-de-terceiros/prestacoes/{id}/imprimir",
        print_statement,
    );
    route.post(
        "/erp/financeiro/valores-de-terceiros/clientes/{id}/dados-bancarios",
        save_bank_details,
    );
    route.delete(
        "/erp/financeiro/valores-de-terceiros/clientes/{id}/dados-bancarios",
        delete_bank_details,
    );
}

#[derive(Serialize, FromRow)]
struct ClientChoice {
    id: i64,
    name: String,
}

#[derive(Serialize)]
struct CaseChoice {
    id: i64,
    contact_id: Option<i64>,
    reference: String,
}

#[derive(Serialize)]
struct RetentionAgreementChoice {
    id: i64,
    legal_case_id: i64,
    contact_id: i64,
    version: i32,
    fee_kind: String,
    /// The days on which this version is in force.
    valid_from: String,
    valid_until: Option<String>,
    case_reference: String,
    reference: String,
}

#[derive(Serialize)]
struct ExpenseChoice {
    id: i64,
    contact_id: i64,
    client_name: String,
    amount_cents: String,
}

#[derive(Serialize)]
struct AccountChoice {
    id: i64,
    name: String,
    kind: String,
    active: bool,
}

fn target_id(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(number) => number.as_i64(),
        Value::String(id) => id.parse().ok(),
        _ => None,
    }
}

fn target_ids(values: &[Value]) -> laravel::Result<Vec<i64>> {
    values
        .iter()
        .map(|value| target_id(Some(value)).ok_or_else(|| laravel::abort(404)))
        .collect()
}

async fn ensure_exists(firm_id: i64, table: &'static str, id: i64) -> laravel::Result<()> {
    let found = match table {
        "contacts" => !db::query!("SELECT id FROM contacts WHERE firm_id={firm_id} AND id={id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "legal_cases" => !db::query!("SELECT id FROM legal_cases WHERE firm_id={firm_id} AND id={id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "finance_accounts" => !db::query!("SELECT id FROM finance_accounts WHERE firm_id={firm_id} AND id={id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "client_fund_receipts" => {
            !db::query!("SELECT id FROM client_fund_receipts WHERE firm_id={firm_id} AND id={id}")
                .select_as::<(i64,)>()
                .await?
                .is_empty()
        }
        _ => ensure_client_fund_row_exists(firm_id, table, id).await?,
    };
    if !found {
        return Err(laravel::abort(404));
    }
    Ok(())
}

/// The records behind a statement.
async fn ensure_client_fund_row_exists(firm_id: i64, table: &str, id: i64) -> laravel::Result<bool> {
    let found = match table {
        "fee_retention_authorizations" => {
            !db::query!("SELECT id FROM fee_retention_authorizations WHERE firm_id={firm_id} AND id={id}")
                .select_as::<(i64,)>()
                .await?
                .is_empty()
        }
        "case_expenses" => !db::query!("SELECT id FROM case_expenses WHERE firm_id={firm_id} AND id={id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "client_fund_statements" => {
            !db::query!("SELECT id FROM client_fund_statements WHERE firm_id={firm_id} AND id={id}")
                .select_as::<(i64,)>()
                .await?
                .is_empty()
        }
        "case_fee_agreements" => !db::query!("SELECT id FROM case_fee_agreements WHERE firm_id={firm_id} AND id={id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "finance_titles" => !db::query!("SELECT id FROM finance_titles WHERE firm_id={firm_id} AND id={id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        // Not a missing record: the page would say so for every record of that table (#519).
        _ => return Err(laravel::abort_with(500, "client funds: no check for this table")),
    };
    Ok(found)
}

use laravel::db;
use laravel::prelude::*;
use laravel::time::civil::Date;
use serde::Serialize;

mod approvals;
mod entries;
mod rates;
mod report;
mod support;

pub use approvals::{approvals, approve, reopen};
pub use entries::{can_access_entries, destroy, index, minutes_by_day, minutes_by_day_unsealed, store, submit, update};
pub use rates::{billing_config, rates, save_billing_config, save_rate_band, update_member_rate};
pub use report::{ReportFilters, report, report_csv};

pub use entries::{NewEntry, check_new, create_entry};

const INDEX: &str = "/erp/horas";

pub fn routes(route: &mut Router) {
    route.get(INDEX, index);
    route.post(INDEX, store);
    route.put("/erp/horas/{id}", update);
    route.delete("/erp/horas/{id}", destroy);
    route.post("/erp/horas/{id}/enviar", submit);
    route.get("/erp/horas/aprovacoes", approvals);
    route.post("/erp/horas/{id}/aprovacao", approve);
    route.post("/erp/horas/{id}/reabrir", reopen);
    route.get("/erp/horas/tarifas", rates);
    route.post("/erp/horas/tarifas/membros", update_member_rate);
    route.post("/erp/horas/tarifas/faixas", save_rate_band);
    route.get("/erp/horas/processos/{case_id}/configuracao", billing_config);
    route.post("/erp/horas/processos/{case_id}/configuracao", save_billing_config);
    route.get("/erp/horas/relatorio", report);
    route.get("/erp/horas/relatorio.csv", report_csv);
}

#[derive(db::FromRow)]
struct EntryRow {
    id: i64,
    legal_case_id: i64,
    case_title: String,
    worked_on: Date,
    minutes: i32,
    description: laravel::crypt::Encrypted<String>,
    billable: bool,
    status: String,
    membership_id: i64,
    member_id: i64,
    member_name: String,
    rate_cents_snapshot: Option<i64>,
    band_code_snapshot: Option<String>,
}

#[derive(db::FromRow, Serialize)]
struct RateBand {
    id: i64,
    code: String,
    name: String,
}

#[derive(db::FromRow, Serialize)]
struct CaseOption {
    id: i64,
    title: String,
}

#[derive(db::FromRow, Serialize)]
struct MemberRate {
    id: i64,
    name: String,
    default_hourly_rate_cents: Option<String>,
    rate_band_id: i64,
}

#[derive(db::FromRow, Serialize)]
struct BillingConfigProps {
    billing_mode: String,
    blended_rate_cents: Option<String>,
    mask_rates: bool,
}

#[derive(db::FromRow, Serialize)]
struct RateOverrideProp {
    rate_band_id: i64,
    rate_cents: String,
}

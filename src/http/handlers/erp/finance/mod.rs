//! Finance routes for rule 8, rule 20's minimum Livro-Caixa export, rules 21 and 22.
use laravel::db;
use laravel::prelude::*;
use serde_json::Value;

mod accounts;
mod book;
mod collection;
mod entries;
mod month_closing;
mod receiving;
mod reconciliation;
mod title_duties;
mod title_filters;
mod title_sources;
mod titles;

use accounts::*;
pub use book::*;
use collection::*;
use entries::*;
use month_closing::*;
use reconciliation::*;
use title_duties::*;
use title_filters::*;
use title_sources::*;
use titles::*;

const PATH: &str = "/erp/financeiro";

pub fn routes(route: &mut Router) {
    route.get(PATH, index);
    route.post("/erp/financeiro/contas", create_account);
    route.patch("/erp/financeiro/contas/{id}", deactivate_account);
    route.post("/erp/financeiro/contas/{id}/reativar", reactivate_account);
    route.put("/erp/financeiro/contas/{id}/recebimento", receiving::set_receiving);
    route.post("/erp/financeiro/categorias", create_category);
    route.patch("/erp/financeiro/categorias/{id}", update_category);
    route.post("/erp/financeiro/lancamentos", create_entry);
    route.post("/erp/financeiro/lancamentos/{id}/estornos", reverse_entry);
    route.post("/erp/financeiro/transferencias", transfer);
    route.patch("/erp/financeiro/configuracoes", update_fiscal_profile);
    route.get("/erp/financeiro/livro-caixa", show_book);
    route.get("/erp/financeiro/livro-caixa.csv", export_book);
    route.get("/erp/financeiro/titulos", title_index);
    route.get("/erp/financeiro/fluxo-de-caixa", cash_flow_index);
    route.get("/erp/financeiro/fluxo-de-caixa.csv", export_cash_flow);
    route.get("/erp/financeiro/inadimplencia", aging_index);
    route.get("/erp/financeiro/indices", economic_indices_index);
    route.post("/erp/financeiro/indices", save_economic_index);
    route.post("/erp/financeiro/titulos/{id}/encargos", save_title_charges);
    route.get("/erp/financeiro/titulos/{id}/encargos", preview_title_charges);
    route.post("/erp/financeiro/titulos/{id}/lembretes", save_title_reminders);
    route.patch("/erp/financeiro/lembretes/configuracoes", update_reminder_settings);
    route.get("/erp/financeiro/titulos.csv", export_titles);
    route.post("/erp/financeiro/titulos", create_title);
    route.post("/erp/financeiro/titulos/{id}/baixas", settle_title);
    route.post("/erp/financeiro/baixas/{id}/estornos", undo_title_settlement);
    route.post("/erp/financeiro/titulos/{id}/cancelamentos", cancel_title);
    route.get("/erp/financeiro/fechamento", show_month_closing);
    route.post("/erp/financeiro/fechamento", close_month);
    route.post("/erp/financeiro/fechamento/reaberturas", reopen_month);
    reconciliation_routes(route);
}

fn reconciliation_routes(route: &mut Router) {
    route.get("/erp/financeiro/conciliacao", reconciliation_index);
    route.get("/erp/financeiro/conciliacao/importacoes/{id}", reconciliation_import);
    route.post("/erp/financeiro/conciliacao/importacoes", import_statement);
    route.post(
        "/erp/financeiro/conciliacao/linhas/{id}/conciliar",
        confirm_reconciliation,
    );
    route.post(
        "/erp/financeiro/conciliacao/linhas/{id}/lancamento",
        create_reconciliation_entry,
    );
    route.post(
        "/erp/financeiro/conciliacao/linhas/{id}/ignorar",
        ignore_reconciliation_line,
    );
    route.post(
        "/erp/financeiro/conciliacao/linhas/{id}/reativar",
        unignore_reconciliation_line,
    );
    route.post(
        "/erp/financeiro/conciliacao/linhas/{id}/desfazer",
        unmatch_reconciliation_line,
    );
}

fn target_id(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(number) => number.as_i64(),
        Value::String(id) => id.parse().ok(),
        _ => None,
    }
}

async fn ensure_exists(firm_id: i64, table: &'static str, id: i64) -> laravel::Result<()> {
    let found = match table {
        "finance_accounts" => !db::query!("SELECT id FROM finance_accounts WHERE firm_id = {firm_id} AND id = {id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "finance_categories" => {
            !db::query!("SELECT id FROM finance_categories WHERE firm_id = {firm_id} AND id = {id}")
                .select_as::<(i64,)>()
                .await?
                .is_empty()
        }
        "finance_entries" => !db::query!("SELECT id FROM finance_entries WHERE firm_id = {firm_id} AND id = {id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "finance_titles" => !db::query!("SELECT id FROM finance_titles WHERE firm_id = {firm_id} AND id = {id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        _ => ensure_bank_or_contact_exists(firm_id, table, id).await?,
    };
    if found { Ok(()) } else { Err(laravel::abort(404)) }
}

/// Bank statement, contact, legal case and economic index rows; any other table is reported as missing.
async fn ensure_bank_or_contact_exists(firm_id: i64, table: &str, id: i64) -> laravel::Result<bool> {
    let found = match table {
        "bank_statement_imports" => {
            !db::query!("SELECT id FROM bank_statement_imports WHERE firm_id = {firm_id} AND id = {id}")
                .select_as::<(i64,)>()
                .await?
                .is_empty()
        }
        "bank_statement_lines" => {
            !db::query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm_id} AND id = {id}")
                .select_as::<(i64,)>()
                .await?
                .is_empty()
        }
        "contacts" => !db::query!("SELECT id FROM contacts WHERE firm_id = {firm_id} AND id = {id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "legal_cases" => !db::query!("SELECT id FROM legal_cases WHERE firm_id = {firm_id} AND id = {id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "economic_indices" => !db::query!("SELECT id FROM economic_indices WHERE firm_id = {firm_id} AND id = {id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        _ => false,
    };
    Ok(found)
}

fn valid_date(value: &str) -> bool {
    let Some((year, month, day)) = parse_date_parts(value) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    (1..=days).contains(&day)
}

fn valid_month(value: &str) -> bool {
    let Some((year, month)) = value.split_once('-') else {
        return false;
    };
    year.len() == 4
        && year.bytes().all(|digit| digit.is_ascii_digit())
        && month.len() == 2
        && month.parse::<u8>().is_ok_and(|month| (1..=12).contains(&month))
}

fn valid_competence_month(value: &str) -> bool {
    value.ends_with("-01") && valid_date(value)
}

fn parse_date_parts(value: &str) -> Option<(u32, u32, u32)> {
    let mut parts = value.split('-');
    let year = parts.next()?;
    let month = parts.next()?;
    let day = parts.next()?;
    if parts.next().is_some() || year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return None;
    }
    Some((year.parse().ok()?, month.parse().ok()?, day.parse().ok()?))
}

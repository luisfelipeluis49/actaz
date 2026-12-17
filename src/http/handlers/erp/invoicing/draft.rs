use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, LegalCase, SealedCaseView, User};
use crate::services::{case_expenses, invoicing};
use laravel::auth::Authenticated;
use laravel::db;
use laravel::prelude::*;
use serde_json::Value;

use super::{PATH, field_error, value_i64};

pub(super) async fn store_draft(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let input: Value = request.parse()?;
    if input.get("client_is_company").is_some_and(|value| !value.is_null()) {
        user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    }
    let parsed_client_id = input.get("client_id").and_then(value_i64);
    let client_id = if let Some(client_id) = parsed_client_id {
        let client = db::query!("SELECT contact_type FROM contacts WHERE firm_id={ctx.firm.id} AND id={client_id}")
            .scalar::<String>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if client != "client" {
            return Err(laravel::abort(404));
        }
        Some(client_id)
    } else {
        None
    };
    let raw_ids = input.get("time_entry_ids").and_then(Value::as_array);
    let raw_expense_ids = input.get("expense_ids").and_then(Value::as_array);
    let mut resolved = std::collections::BTreeMap::<i64, i64>::new();
    if let Some(raw_ids) = raw_ids {
        for raw in raw_ids {
            let Some(entry_id) = value_i64(raw) else { continue };
            let row=db::query!("SELECT te.legal_case_id,lc.contact_id FROM time_entries te JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id
                WHERE te.firm_id={ctx.firm.id} AND te.id={entry_id}").select_one_as::<(i64,Option<i64>)>().await?.ok_or_else(||laravel::abort(404))?;
            if client_id.is_some_and(|client_id| row.1 != Some(client_id)) {
                return Err(laravel::abort(404));
            }
            if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(row.0)).await? {
                return Err(laravel::abort(404));
            }
            resolved.insert(entry_id, row.0);
        }
    }
    let mut resolved_expenses = std::collections::BTreeMap::<i64, i64>::new();
    if let Some(raw_expense_ids) = raw_expense_ids {
        for raw in raw_expense_ids {
            let Some(expense_id) = value_i64(raw) else { continue };
            let expense = case_expenses::one(ctx.firm.id, expense_id).await?;
            let case_id = expense.legal_case_id.ok_or_else(|| laravel::abort(404))?;
            if client_id.is_some_and(|client_id| expense.contact_id != Some(client_id))
                || !LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await?
            {
                return Err(laravel::abort(404));
            }
            resolved_expenses.insert(expense_id, case_id);
        }
    }
    let client_id = client_id.ok_or_else(|| field_error("client_id", "Selecione o cliente."))?;
    let mut parsed = Vec::with_capacity(raw_ids.map_or(0, Vec::len));
    if let Some(ids) = raw_ids {
        for raw in ids {
            let id =
                value_i64(raw).ok_or_else(|| field_error("time_entry_ids", "Identificador de atividade inválido."))?;
            let case_id = *resolved.get(&id).ok_or_else(|| laravel::abort(404))?;
            let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
            if case.is_sealed {
                SealedCaseView::record(user.id, &case, "invoice_queue").await?;
            }
            parsed.push(id);
        }
    }
    let mut parsed_expenses = Vec::with_capacity(raw_expense_ids.map_or(0, Vec::len));
    if let Some(ids) = raw_expense_ids {
        for raw in ids {
            let id = value_i64(raw).ok_or_else(|| field_error("expense_ids", "Identificador de despesa inválido."))?;
            let case_id = *resolved_expenses.get(&id).ok_or_else(|| laravel::abort(404))?;
            let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
            if case.is_sealed {
                SealedCaseView::record(user.id, &case, "invoice_queue").await?;
            }
            parsed_expenses.push(id);
        }
    }
    if parsed.is_empty() && parsed_expenses.is_empty() {
        return Err(field_error(
            "time_entry_ids",
            "Selecione atividades ou despesas para faturar.",
        ));
    }
    let client_is_company = match input.get("client_is_company") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(value)) => Some(*value),
        Some(_) => return Err(field_error("client_is_company", "Informe pessoa física ou jurídica.")),
    };
    let public_body_payer = input.get("public_body_payer").and_then(Value::as_bool).unwrap_or(false);
    if input
        .get("public_body_payer")
        .is_some_and(|value| !value.is_null() && !value.is_boolean())
    {
        return Err(field_error(
            "public_body_payer",
            "Informe se o pagador é órgão público.",
        ));
    }
    let free_text = match input.get("free_text") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.as_str()),
        Some(_) => return Err(field_error("free_text", "Informe um texto adicional válido.")),
    };
    let month = input
        .get("competence_month")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| {
            laravel::now()
                .in_tz("America/Sao_Paulo")
                .map(|d| format!("{}-01", &d.date().to_string()[..7]))
                .unwrap_or_default()
        });
    if input
        .get("competence_month")
        .is_some_and(|value| !value.is_null() && !value.is_string())
    {
        return Err(field_error("competence_month", "Informe uma competência válida."));
    }
    let _ = invoicing::create_draft_with_expenses(
        ctx.firm.id,
        client_id,
        &parsed,
        &parsed_expenses,
        &month,
        public_body_payer,
        client_is_company,
        free_text.filter(|text| !text.trim().is_empty()),
        user.id,
    )
    .await?;
    Ok(Redirect::to(PATH))
}

pub(super) async fn destroy_draft(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    invoicing::delete_draft(ctx.firm.id, id, user.id).await?;
    Ok(Redirect::to(PATH))
}

//! Consolidated invoicing routes (#45).
use laravel::auth::Authenticated;
use laravel::crypt::Encrypted;
use laravel::db;
use laravel::http::{Download, UploadedFile};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, LegalCase, SealedCaseView, User};
use crate::services::{case_expenses, finance, invoicing};

const PATH: &str = "/erp/financeiro/faturamento";

pub fn routes(route: &mut Router) {
    route.get(PATH, index);
    route.get("/erp/financeiro/faturamento.csv", export_csv);
    route.patch("/erp/financeiro/faturamento/configuracoes", update_iss_settings);
    route.post(PATH, store_draft);
    route.delete("/erp/financeiro/faturamento/{id}", destroy_draft);
    route.post("/erp/financeiro/faturamento/{id}/itens/tempo", add_time_item);
    route.post("/erp/financeiro/faturamento/{id}/itens/despesas", add_expense_item);
    route.post("/erp/financeiro/faturamento/{id}/itens/manuais", add_manual_item);
    route.delete("/erp/financeiro/faturamento/{id}/itens/{item_id}", remove_draft_item);
    route.post("/erp/financeiro/faturamento/{id}/emissao", emit);
    route.post("/erp/financeiro/faturamento/{id}/cancelamentos", cancel);
    route.patch("/erp/financeiro/faturamento/{id}/nsfe", update_nsfe);
    route.get("/erp/financeiro/faturamento/{id}/nsfe.xml", download_nsfe_xml);
    route.get("/erp/financeiro/faturamento/{id}/cliente", client_view);
}

#[laravel::input]
#[validate(authenticated)]
struct TimeItemInput {
    time_entry_id: Option<Value>,
}
#[laravel::input]
#[validate(authenticated)]
struct ExpenseItemInput {
    expense_id: Option<Value>,
}
#[laravel::input]
#[validate(authenticated)]
struct ManualItemInput {
    description: String,
    amount_brl: String,
}
#[laravel::input]
#[validate(authenticated)]
struct NsfeInput {
    nsfe_number: Option<String>,
    nsfe_issued_on: Option<String>,
    #[validate(extensions("xml").message("Anexe um XML de NFS-e válido."), max_kilobytes(1024).message("O XML deve ter no máximo 1 MB."))]
    nsfe_xml: Option<UploadedFile>,
}
#[laravel::input]
#[validate(authenticated)]
struct CancelInput {
    reason: String,
}
#[laravel::input]
#[validate(authenticated)]
struct IssSettingsInput {
    iss_retention_percent: String,
    iss_fixo: bool,
}

#[laravel::query]
struct InvoiceFilterTargets {
    status: Option<Value>,
    client_id: Option<Value>,
    month: Option<Value>,
}

async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let can_manage = FinancePolicy::manage(&user, ctx.firm.id).await;
    let mut queue = if can_manage {
        invoicing::queue(ctx.firm.id).await?
    } else {
        vec![]
    };
    let mut queue_visible = Vec::new();
    let mut restricted = std::collections::BTreeMap::<i64, (String, usize, i128)>::new();
    for row in queue.drain(..) {
        if LegalCase::can_view_id(user.id, ctx.firm.id, Some(row.legal_case_id)).await? {
            let case = LegalCase::find_visible(user.id, ctx.firm.id, row.legal_case_id).await?;
            if case.is_sealed {
                SealedCaseView::record(user.id, &case, "invoice_queue").await?;
            }
            queue_visible.push(json!({"time_entry_id":row.time_entry_id,"client_id":row.client_id,"client_name":row.client_name,
                "legal_case_id":row.legal_case_id,"case_label":row.case_label,"minutes":row.minutes,"band_code":row.band_code,
                "amount_cents":row.amount_cents}));
        } else {
            let amount = row.amount_cents.parse::<i128>().unwrap_or_default();
            let entry = restricted.entry(row.client_id).or_insert((row.client_name, 0, 0));
            entry.1 += 1;
            entry.2 += amount;
        }
    }
    let restricted=restricted.into_iter().map(|(client_id,(client_name,count,amount))| json!({
        "client_id":client_id,"client_name":client_name,"case_label":"Processo restrito","count":count,"amount_cents":amount.to_string()
    })).collect::<Vec<_>>();
    let mut expense_queue = Vec::new();
    let mut restricted_expenses = std::collections::BTreeMap::<i64, (String, usize, i128)>::new();
    if can_manage {
        for row in invoicing::expense_queue(ctx.firm.id).await? {
            if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(row.legal_case_id)).await? {
                let amount = row.amount_cents.parse::<i128>().unwrap_or_default();
                let group = restricted_expenses
                    .entry(row.client_id)
                    .or_insert((row.client_name, 0, 0));
                group.1 += 1;
                group.2 += amount;
                continue;
            }
            let case = LegalCase::find_visible(user.id, ctx.firm.id, row.legal_case_id).await?;
            if case.is_sealed {
                SealedCaseView::record(user.id, &case, "invoice_queue").await?;
            }
            expense_queue.push(json!({"expense_id":row.expense_id,"client_id":row.client_id,"client_name":row.client_name,
                "legal_case_id":row.legal_case_id,"case_label":if case.is_sealed {"Processo restrito"} else {row.case_label.as_str()},
                "incurred_on":row.incurred_on,"amount_cents":row.amount_cents}));
        }
    }
    let restricted_expenses = restricted_expenses
        .into_iter()
        .map(|(client_id, (client_name, count, amount))| {
            json!({
                "client_id":client_id,"client_name":client_name,"count":count,"amount_cents":amount.to_string()
            })
        })
        .collect::<Vec<_>>();
    let (invoices, filters) = filtered_invoices(ctx.firm.id, &request).await?;
    let mut drafts = std::collections::BTreeMap::<i64, Vec<invoicing::InvoiceItemRow>>::new();
    for invoice in invoices.iter().filter(|invoice| invoice.status == "rascunho") {
        drafts.insert(invoice.id, invoicing::draft_items(ctx.firm.id, invoice.id).await?);
    }
    let can_add_manual = FinancePolicy::administer_accounts(&user, ctx.firm.id).await;
    let categories = finance::categories(ctx.firm.id).await?;
    let fiscal =
        db::query!("SELECT legal_form,tax_regime,iss_retention_bps,iss_fixo FROM firms WHERE id={ctx.firm.id}")
            .select_one_as::<(String, String, i32, bool)>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
    let now = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    let month = format!("{}-01", &now[..7]);
    Ok(inertia::render(
        "Erp/Finance/Invoicing",
        props! {firm=>ctx.firm,queue=>queue_visible,restricted=>restricted,expense_queue=>expense_queue,restricted_expenses=>restricted_expenses,
        invoices=>invoices,drafts=>drafts,categories=>categories,can_manage=>can_manage,can_add_manual=>can_add_manual,month=>month,filters=>filters,
        today=>now,legal_form=>fiscal.0,tax_regime=>fiscal.1,iss_retention_bps=>fiscal.2,iss_fixo=>fiscal.3},
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn export_csv(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let (invoices, _) = filtered_invoices(ctx.firm.id, &request).await?;
    let mut csv=vec!["numero,cliente,status,emissao,vencimento,competencia,bruto_honorarios_centavos,reembolsos_centavos,irrf_centavos,csrf_centavos,iss_centavos,total_a_receber_centavos,nsfe".to_owned()];
    for invoice in invoices {
        csv.push(format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{}",
            crate::services::timesheets::csv_cell(invoice.invoice_number.as_deref().unwrap_or("Rascunho")),
            crate::services::timesheets::csv_cell(&invoice.client_name),
            crate::services::timesheets::csv_cell(&invoice.status),
            invoice.issued_on.as_deref().unwrap_or(""),
            invoice.due_on.as_deref().unwrap_or(""),
            invoice.competence_month,
            invoice.gross_cents,
            invoice.expense_cents,
            invoice.irrf_cents,
            invoice.csrf_cents,
            invoice.iss_cents,
            invoice.net_cents,
            crate::services::timesheets::csv_cell(invoice.nsfe_number.as_deref().unwrap_or(""))
        ));
    }
    Ok(Download::new("faturas.csv", (csv.join("\r\n") + "\r\n").into_bytes())
        .content_type("text/csv; charset=utf-8")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response())
}

async fn filtered_invoices(firm_id: i64, request: &Request) -> laravel::Result<(Vec<invoicing::InvoiceRow>, Value)> {
    let targets: InvoiceFilterTargets = request.query().await?;
    let client_id = match targets.client_id.as_ref() {
        Some(value) => {
            let id = value
                .as_i64()
                .or_else(|| value.as_str().and_then(|v| v.parse().ok()))
                .ok_or_else(|| field_error("client_id", "Cliente inválido."))?;
            if !db::query!("SELECT id FROM contacts WHERE firm_id={firm_id} AND id={id}")
                .scalar::<i64>()
                .await?
                .is_some()
            {
                return Err(laravel::abort(404));
            }
            Some(id)
        }
        None => None,
    };
    let status = targets
        .status
        .and_then(|value| value.as_str().map(str::to_owned))
        .filter(|value| !value.is_empty());
    if status
        .as_deref()
        .is_some_and(|value| !matches!(value, "rascunho" | "emitida" | "cancelada"))
    {
        return Err(field_error("status", "Selecione um status válido."));
    }
    let month = targets
        .month
        .and_then(|value| value.as_str().map(str::to_owned))
        .filter(|value| !value.is_empty());
    if month.as_deref().is_some_and(|value| {
        value.len() != 7
            || !value
                .chars()
                .enumerate()
                .all(|(i, c)| if i == 4 { c == '-' } else { c.is_ascii_digit() })
    }) {
        return Err(field_error("month", "Informe uma competência válida."));
    }
    let mut rows = invoicing::invoices(firm_id).await?;
    rows.retain(|row| {
        status.as_ref().is_none_or(|value| &row.status == value)
            && client_id.is_none_or(|value| row.client_contact_id == value)
            && month
                .as_ref()
                .is_none_or(|value| row.competence_month.starts_with(value))
    });
    Ok((rows, json!({"status":status,"client_id":client_id,"month":month})))
}

async fn store_draft(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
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

async fn emit(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    if !db::query!("SELECT id FROM invoices WHERE firm_id={ctx.firm.id} AND id={id}")
        .scalar::<i64>()
        .await?
        .is_some()
    {
        return Err(laravel::abort(404));
    }
    // Parse generic JSON first so a foreign category or hidden case is resolved before malformed dates.
    let input: Value = request.parse()?;
    let case_ids = db::query!("SELECT legal_case_id FROM (
            SELECT te.legal_case_id FROM invoice_items ii JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id
                WHERE ii.firm_id={ctx.firm.id} AND ii.invoice_id={id} AND ii.kind='tempo'
            UNION SELECT case_expense_id_case.legal_case_id FROM invoice_items ii
                JOIN case_expenses case_expense_id_case ON case_expense_id_case.firm_id=ii.firm_id AND case_expense_id_case.id=ii.case_expense_id
                WHERE ii.firm_id={ctx.firm.id} AND ii.invoice_id={id} AND ii.kind='despesa'
        ) linked_cases ORDER BY legal_case_id")
        .select_as::<(i64,)>().await?.into_iter().map(|row| row.0).collect::<Vec<_>>();
    for case_id in case_ids {
        if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await? {
            return Err(laravel::abort_with(
                403,
                "A fatura contém itens de processo restrito ao seu acesso",
            ));
        }
    }
    let category_id = input
        .get("category_id")
        .and_then(value_i64)
        .ok_or_else(|| field_error("category_id", "Selecione uma categoria de receita."))?;
    if !db::query!("SELECT id FROM finance_categories WHERE firm_id={ctx.firm.id} AND id={category_id}")
        .scalar::<i64>()
        .await?
        .is_some()
    {
        return Err(laravel::abort(404));
    }
    let due_on = input
        .get("due_on")
        .and_then(Value::as_str)
        .ok_or_else(|| field_error("due_on", "Informe uma data de vencimento válida."))?;
    let issued_on = input.get("issued_on").and_then(Value::as_str);
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    invoicing::emit(
        ctx.firm.id,
        id,
        category_id,
        due_on,
        issued_on.unwrap_or(&today),
        user.id,
    )
    .await?;
    Ok(Redirect::to(PATH))
}

async fn destroy_draft(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    invoicing::delete_draft(ctx.firm.id, id, user.id).await?;
    Ok(Redirect::to(PATH))
}

async fn add_time_item(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let client_id = db::query!(
        "SELECT client_contact_id FROM invoices WHERE firm_id={ctx.firm.id} AND id={id} AND status='rascunho'"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let input: TimeItemInput = request.parse()?;
    let entry_id = input
        .time_entry_id
        .as_ref()
        .and_then(value_i64)
        .ok_or_else(|| field_error("time_entry_id", "Selecione uma atividade."))?;
    let entry = db::query!("SELECT te.legal_case_id,lc.contact_id FROM time_entries te JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id WHERE te.firm_id={ctx.firm.id} AND te.id={entry_id}")
        .select_one_as::<(i64, Option<i64>)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if entry.1 != Some(client_id) {
        return Err(laravel::abort(404));
    }
    let case = LegalCase::find_visible(user.id, ctx.firm.id, entry.0).await?;
    if case.is_sealed {
        SealedCaseView::record(user.id, &case, "invoice_draft_item").await?;
    }
    invoicing::add_time_entry(ctx.firm.id, id, entry_id, user.id).await?;
    Ok(Redirect::to(PATH))
}

async fn add_expense_item(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let client_id = db::query!(
        "SELECT client_contact_id FROM invoices WHERE firm_id={ctx.firm.id} AND id={id} AND status='rascunho'"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let input: ExpenseItemInput = request.parse()?;
    let expense_id = input
        .expense_id
        .as_ref()
        .and_then(value_i64)
        .ok_or_else(|| field_error("expense_id", "Selecione uma despesa reembolsável."))?;
    let expense = case_expenses::one(ctx.firm.id, expense_id).await?;
    let case_id = expense.legal_case_id.ok_or_else(|| laravel::abort(404))?;
    if expense.contact_id != Some(client_id) || !LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await? {
        return Err(laravel::abort(404));
    }
    let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    if case.is_sealed {
        SealedCaseView::record(user.id, &case, "invoice_draft_item").await?;
    }
    invoicing::add_case_expense(ctx.firm.id, id, expense_id, user.id).await?;
    Ok(Redirect::to(PATH))
}

async fn add_manual_item(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    if !db::query!("SELECT id FROM invoices WHERE firm_id={ctx.firm.id} AND id={id} AND status='rascunho'")
        .scalar::<i64>()
        .await?
        .is_some()
    {
        return Err(laravel::abort(404));
    }
    let input: ManualItemInput = request.parse()?;
    invoicing::add_manual_item(ctx.firm.id, id, &input.description, &input.amount_brl, user.id).await?;
    Ok(Redirect::to(PATH))
}

async fn remove_draft_item(
    Authenticated(user): Authenticated<User>,
    Params((id, item_id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let item = db::query!(
        "SELECT ii.kind,COALESCE(te.legal_case_id,ii.legal_case_id_snapshot,e.legal_case_id) FROM invoice_items ii
        LEFT JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id
        LEFT JOIN case_expenses e ON e.firm_id=ii.firm_id AND e.id=ii.case_expense_id
        WHERE ii.firm_id={ctx.firm.id} AND ii.invoice_id={id} AND ii.id={item_id}"
    )
    .select_one_as::<(String, Option<i64>)>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    if item.0 == "tempo" || item.0 == "despesa" {
        let case_id = item.1.ok_or_else(|| laravel::abort(404))?;
        if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await? {
            return Err(laravel::abort(404));
        }
    } else {
        user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    }
    invoicing::remove_draft_item(ctx.firm.id, id, item_id, user.id).await?;
    Ok(Redirect::to(PATH))
}

async fn cancel(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    if !db::query!("SELECT id FROM invoices WHERE firm_id={ctx.firm.id} AND id={id}")
        .scalar::<i64>()
        .await?
        .is_some()
    {
        return Err(laravel::abort(404));
    }
    let input: CancelInput = request.parse()?;
    invoicing::cancel(ctx.firm.id, id, &input.reason, user.id).await?;
    Ok(Redirect::to(PATH))
}

async fn update_nsfe(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    if !db::query!("SELECT id FROM invoices WHERE firm_id={ctx.firm.id} AND id={id}")
        .scalar::<i64>()
        .await?
        .is_some()
    {
        return Err(laravel::abort(404));
    }
    let input: NsfeInput = request.validate().await?;
    let xml = if let Some(file) = input.nsfe_xml.as_ref() {
        if file.size() > 1_048_576 {
            return Err(field_error("nsfe_xml", "O XML deve ter no máximo 1 MB."));
        }
        let bytes = file.bytes().await?;
        Some(
            String::from_utf8(bytes)
                .map_err(|_| field_error("nsfe_xml", "O XML deve estar em UTF-8 e ser bem formado."))?,
        )
    } else {
        None
    };
    let changed = invoicing::update_nsfe(
        ctx.firm.id,
        id,
        input.nsfe_number.as_deref(),
        input.nsfe_issued_on.as_deref(),
        xml.as_deref(),
        user.id,
    )
    .await?;
    if !changed {
        if request.header("x-inertia").is_some() {
            return Ok(index(Authenticated(user), request).await?.into_response());
        }
        return Ok((StatusCode::OK, Json(json!({"unchanged":true}))).with_header("cache-control", "private, no-store"));
    }
    Ok(Redirect::to(PATH).into_response())
}

async fn download_nsfe_xml(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let xml = invoicing::nsfe_xml(ctx.firm.id, id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(Download::new(format!("fatura-{id}-nsfe.xml"), xml.into_bytes())
        .content_type("application/xml; charset=utf-8")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response())
}

async fn update_iss_settings(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let input: IssSettingsInput = request.validate().await?;
    let bps = parse_iss_retention_percent(&input.iss_retention_percent).ok_or_else(|| {
        field_error(
            "iss_retention_percent",
            "Informe uma alíquota entre 0% e 100%, com até duas casas decimais.",
        )
    })?;
    invoicing::update_iss_settings(ctx.firm.id, bps, input.iss_fixo, user.id).await?;
    Ok(Redirect::to(PATH))
}

async fn client_view(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let invoice=db::query!("SELECT id,status,invoice_number,issued_on::text AS issued_on,due_on::text AS due_on,competence_month::text AS competence_month,
        gross_cents::text,expense_cents::text,irrf_cents::text,csrf_cents::text,csrf_cumulative_cents::text,iss_cents::text,net_cents::text,nsfe_number,nsfe_issued_on::text,
        public_body_payer, (SELECT legal_form FROM firms WHERE id=invoices.firm_id)='autonomo_pf' AS autonomous,
        (SELECT tax_regime FROM firms WHERE id=invoices.firm_id)='simples_nacional' AS simples_nacional
        FROM invoices WHERE firm_id={ctx.firm.id} AND id={id} AND status IN ('emitida','cancelada')").select_as::<ClientInvoice>().await?.into_iter().next().ok_or_else(||laravel::abort(404))?;
    let items = db::query!(
        "SELECT ii.id,ii.kind,ii.description,ii.amount_cents,ii.legal_case_id_snapshot,ii.case_number_snapshot,
          ii.billing_mode_snapshot,ii.mask_rates_snapshot,ii.minutes_snapshot,ii.worked_on_snapshot::text,
          ii.band_code_snapshot,ii.rate_cents_snapshot::text,ii.member_name_snapshot
         FROM invoice_items ii WHERE ii.firm_id={ctx.firm.id} AND ii.invoice_id={id} ORDER BY ii.id"
    )
    .select_as::<(
        i64,
        String,
        Encrypted<String>,
        i64,
        Option<i64>,
        Option<String>,
        String,
        bool,
        Option<i32>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<Encrypted<String>>,
    )>()
    .await?;
    let reference = invoice
        .competence_month
        .get(5..7)
        .zip(invoice.competence_month.get(0..4))
        .map(|(month, year)| format!("{month}/{year}"))
        .unwrap_or_default();
    let description = format!(
        "Honorários advocatícios — Fatura nº {} — Ref. {reference}",
        invoice.invoice_number.as_deref().unwrap_or("")
    );
    let mut lines = Vec::<(i64, Value)>::new();
    let mut cases = std::collections::BTreeMap::<i64, ClientCaseItems>::new();
    let mut total_minutes = 0_i64;
    for item in items {
        if item.1 == "manual" {
            lines.push((
                item.0,
                json!({
                    "kind":"manual",
                    "description":item.2.as_str(),
                    "minutes":null,
                    "worked_on":null,
                    "amount_cents":item.3.to_string(),
                    "case_label":null,
                    "masked":false,
                    "band_code":null,
                    "rate_cents":null,
                    "member_name":null
                }),
            ));
            continue;
        }
        if item.1 == "despesa" {
            let case_id = item.4.ok_or_else(|| laravel::abort(404))?;
            let can_view = LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await?;
            let sealed = if can_view {
                let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
                if case.is_sealed {
                    SealedCaseView::record(user.id, &case, "invoice_client_view").await?;
                }
                case.is_sealed
            } else {
                false
            };
            let masked = !can_view || sealed;
            lines.push((
                item.0,
                json!({
                    "kind":"despesa","description":"Reembolso de despesas","minutes":null,"worked_on":null,
                    "amount_cents":if masked { Value::Null } else { Value::String(item.3.to_string()) },
                    "case_label":if masked { Some("Processo restrito") } else { item.5.as_deref() },"masked":masked,
                    "band_code":null,"rate_cents":null
                }),
            ));
            continue;
        }
        let (case_label, visible) = if let Some(case_id) = item.4 {
            if LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await? {
                let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
                if case.is_sealed {
                    SealedCaseView::record(user.id, &case, "invoice_client_view").await?;
                }
                (item.5.clone(), true)
            } else {
                (Some("Processo restrito".to_owned()), false)
            }
        } else {
            (item.5.clone(), true)
        };
        let minutes = item.8.unwrap_or_default();
        if visible {
            total_minutes += i64::from(minutes);
        }
        let member_name = item.12.as_ref().map(|value| value.as_str().to_owned());
        if let Some(case_id) = item.4 {
            let group = cases.entry(case_id).or_insert_with(|| ClientCaseItems {
                case_label: case_label.clone(),
                visible,
                masked: item.7,
                billing_mode: item.6.clone(),
                lines: Vec::new(),
            });
            group.lines.push(ClientTimeItem {
                item_id: item.0,
                minutes,
                worked_on: item.9.clone(),
                amount_cents: item.3,
                band_code: item.10.clone(),
                rate_cents: item.11.clone(),
                member_name,
            });
        } else {
            let mut line = json!({"kind":"tempo","description":"Serviços advocatícios","minutes":minutes,
                "worked_on":item.9,"amount_cents":item.3.to_string(),"case_label":case_label,"masked":false,
                "band_code":item.10,"rate_cents":item.11});
            line.as_object_mut().expect("item object").insert(
                "member_name".to_owned(),
                member_name.map(Value::String).unwrap_or(Value::Null),
            );
            lines.push((item.0, line));
        }
    }
    for (_, group) in cases {
        if !group.masked && group.visible {
            for line in group.lines {
                let mut item = json!({
                    "kind":"tempo",
                    "description":"Serviços advocatícios",
                    "minutes":line.minutes,
                    "worked_on":line.worked_on,
                    "amount_cents":line.amount_cents.to_string(),
                    "case_label":group.case_label,
                    "masked":false,
                    "band_code":line.band_code,
                    "rate_cents":line.rate_cents
                });
                item.as_object_mut().expect("item object").insert(
                    "member_name".to_owned(),
                    line.member_name.map(Value::String).unwrap_or(Value::Null),
                );
                lines.push((line.item_id, item));
            }
        } else if group.visible && group.masked && group.billing_mode == "por_hora" {
            let distinct_rates = group
                .lines
                .iter()
                .filter_map(|line| line.rate_cents.as_ref())
                .collect::<std::collections::BTreeSet<_>>();
            if distinct_rates.len() > 1 {
                let mut subtotals = std::collections::BTreeMap::<(String, i64), (i64, i64, i64)>::new();
                for line in group.lines {
                    let band = line.band_code.unwrap_or_else(|| "Faixa".to_owned());
                    let rate = line
                        .rate_cents
                        .and_then(|value| value.parse::<i64>().ok())
                        .unwrap_or_default();
                    let subtotal = subtotals.entry((band, rate)).or_default();
                    subtotal.0 += i64::from(line.minutes);
                    subtotal.1 += line.amount_cents;
                    subtotal.2 = line.item_id;
                }
                for ((band, rate), (minutes, amount, item_id)) in subtotals {
                    lines.push((
                        item_id,
                        json!({
                            "kind":"subtotal",
                            "description":"Subtotal por faixa",
                            "minutes":minutes,
                            "worked_on":null,
                            "amount_cents":amount.to_string(),
                            "case_label":group.case_label,
                            "masked":true,
                            "band_code":band,
                            "rate_cents":rate.to_string()
                        }),
                    ));
                }
                continue;
            }
            let minutes = group.lines.iter().map(|line| i64::from(line.minutes)).sum::<i64>();
            let item_id = group.lines.first().map(|line| line.item_id).unwrap_or_default();
            lines.push((item_id, json!({"kind":"tempo","description":"Serviços advocatícios","minutes":minutes,
                "worked_on":null,"amount_cents":null,"case_label":group.case_label,"masked":true,"band_code":null,"rate_cents":null})));
        } else {
            let minutes = group.lines.iter().map(|line| i64::from(line.minutes)).sum::<i64>();
            let item_id = group.lines.first().map(|line| line.item_id).unwrap_or_default();
            lines.push((
                item_id,
                json!({"kind":"tempo","description":"Serviços advocatícios",
                "minutes":if group.visible { Value::from(minutes) } else { Value::Null },"worked_on":null,"amount_cents":null,
                "case_label":group.case_label,"masked":true,"band_code":null,"rate_cents":null}),
            ));
        }
    }
    lines.sort_by_key(|line| line.0);
    let lines = lines.into_iter().map(|line| line.1).collect::<Vec<_>>();
    let data = json!({"id":invoice.id,"status":invoice.status,"number":invoice.invoice_number,"issued_on":invoice.issued_on,"due_on":invoice.due_on,
        "competence_month":invoice.competence_month,"description":description,"gross_cents":invoice.gross_cents,"expense_cents":invoice.expense_cents,"irrf_cents":invoice.irrf_cents,"csrf_cents":invoice.csrf_cents,
        "csrf_cumulative_cents":invoice.csrf_cumulative_cents,"iss_cents":invoice.iss_cents,"net_cents":invoice.net_cents,"nsfe_number":invoice.nsfe_number,"nsfe_issued_on":invoice.nsfe_issued_on,
        "public_body_payer":invoice.public_body_payer,"autonomous":invoice.autonomous,"simples_nacional":invoice.simples_nacional,
        "total_minutes":total_minutes,"has_free_text":lines.iter().any(|item| item["kind"] == "manual")});
    Ok(
        inertia::render("Erp/Finance/InvoiceClient", props! {invoice=>data,items=>lines})
            .without_ssr()
            .encrypt_history(true)
            .with_header("cache-control", "private, no-store"),
    )
}

fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = laravel::validation::InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

fn value_i64(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|raw| raw.trim().parse().ok()))
}

fn parse_iss_retention_percent(value: &str) -> Option<i32> {
    let value = value.trim();
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > 2
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let whole = whole.parse::<i32>().ok()?;
    let fractional_bps = match fraction.len() {
        0 => 0,
        1 => fraction.parse::<i32>().ok()?.checked_mul(10)?,
        2 => fraction.parse::<i32>().ok()?,
        _ => return None,
    };
    whole
        .checked_mul(100)?
        .checked_add(fractional_bps)
        .filter(|bps| (0..=10_000).contains(bps))
}

#[derive(db::FromRow)]
struct ClientInvoice {
    id: i64,
    status: String,
    invoice_number: Option<String>,
    issued_on: Option<String>,
    due_on: Option<String>,
    competence_month: String,
    gross_cents: String,
    expense_cents: String,
    irrf_cents: String,
    csrf_cents: String,
    csrf_cumulative_cents: String,
    iss_cents: String,
    net_cents: String,
    nsfe_number: Option<String>,
    nsfe_issued_on: Option<String>,
    public_body_payer: bool,
    autonomous: bool,
    simples_nacional: bool,
}

struct ClientCaseItems {
    case_label: Option<String>,
    visible: bool,
    masked: bool,
    billing_mode: String,
    lines: Vec<ClientTimeItem>,
}

struct ClientTimeItem {
    item_id: i64,
    minutes: i32,
    worked_on: Option<String>,
    amount_cents: i64,
    band_code: Option<String>,
    rate_cents: Option<String>,
    member_name: Option<String>,
}

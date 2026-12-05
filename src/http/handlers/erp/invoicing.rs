//! Consolidated invoicing routes (#45).
use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, LegalCase, SealedCaseView, User};
use crate::services::{finance, invoicing};

const PATH: &str = "/erp/financeiro/faturamento";

pub fn routes(route: &mut Router) {
    route.get(PATH, index);
    route.get("/erp/financeiro/faturamento.csv", export_csv);
    route.post(PATH, store_draft);
    route.delete("/erp/financeiro/faturamento/{id}", destroy_draft);
    route.post("/erp/financeiro/faturamento/{id}/emissao", emit);
    route.post("/erp/financeiro/faturamento/{id}/cancelamentos", cancel);
    route.patch("/erp/financeiro/faturamento/{id}/nsfe", update_nsfe);
    route.get("/erp/financeiro/faturamento/{id}/cliente", client_view);
}

#[laravel::input]
#[validate(authenticated)]
struct DraftTargets {
    client_id: Option<Value>,
    time_entry_ids: Option<Vec<Value>>,
}
#[laravel::input]
#[validate(authenticated)]
struct DraftInput {
    competence_month: Option<String>,
    public_body_payer: Option<bool>,
    client_is_company: Option<bool>,
    free_text: Option<String>,
}
#[laravel::input]
#[validate(authenticated)]
struct EmitTargets {
    category_id: Option<Value>,
}
#[laravel::input]
#[validate(authenticated)]
struct EmitInput {
    due_on: String,
    issued_on: Option<String>,
}
#[laravel::input]
#[validate(authenticated)]
struct NsfeInput {
    nsfe_number: Option<String>,
    nsfe_issued_on: Option<String>,
}
#[laravel::input]
#[validate(authenticated)]
struct CancelInput {
    reason: String,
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
        if let Ok(case) = LegalCase::find_visible(user.id, ctx.firm.id, row.legal_case_id).await {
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
    let (invoices, filters) = filtered_invoices(ctx.firm.id, &request).await?;
    let categories = finance::categories(ctx.firm.id).await?;
    let fiscal = db::query!("SELECT legal_form,tax_regime,iss_fixo FROM firms WHERE id={ctx.firm.id}")
        .select_one_as::<(String, String, bool)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let now = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    let month = format!("{}-01", &now[..7]);
    Ok(inertia::render(
        "Erp/Finance/Invoicing",
        props! {firm=>ctx.firm,queue=>queue_visible,restricted=>restricted,
        invoices=>invoices,categories=>categories,can_manage=>can_manage,month=>month,filters=>filters,
        legal_form=>fiscal.0,tax_regime=>fiscal.1,iss_fixo=>fiscal.2},
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn export_csv(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let (invoices, _) = filtered_invoices(ctx.firm.id, &request).await?;
    let mut csv=vec!["numero,cliente,status,emissao,vencimento,competencia,bruto_centavos,irrf_centavos,csrf_centavos,iss_centavos,liquido_centavos,nsfe".to_owned()];
    for invoice in invoices {
        csv.push(format!(
            "{},{},{},{},{},{},{},{},{},{},{},{}",
            crate::services::timesheets::csv_cell(invoice.invoice_number.as_deref().unwrap_or("Rascunho")),
            crate::services::timesheets::csv_cell(&invoice.client_name),
            crate::services::timesheets::csv_cell(&invoice.status),
            invoice.issued_on.as_deref().unwrap_or(""),
            invoice.due_on.as_deref().unwrap_or(""),
            invoice.competence_month,
            invoice.gross_cents,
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
    let targets: DraftTargets = request.parse()?;
    let client_id = targets
        .client_id
        .as_ref()
        .and_then(Value::as_i64)
        .ok_or_else(|| field_error("client_id", "Selecione o cliente."))?;
    let client = db::query!("SELECT contact_type FROM contacts WHERE firm_id={ctx.firm.id} AND id={client_id}")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if client != "client" {
        return Err(laravel::abort(404));
    }
    let ids = targets
        .time_entry_ids
        .ok_or_else(|| field_error("time_entry_ids", "Selecione ao menos uma atividade."))?;
    let mut parsed = Vec::new();
    for raw in ids {
        let id = raw
            .as_i64()
            .ok_or_else(|| field_error("time_entry_ids", "Identificador de atividade inválido."))?;
        let row=db::query!("SELECT te.legal_case_id,lc.contact_id FROM time_entries te JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id
            WHERE te.firm_id={ctx.firm.id} AND te.id={id}").select_one_as::<(i64,Option<i64>)>().await?.ok_or_else(||laravel::abort(404))?;
        if row.1 != Some(client_id) {
            return Err(laravel::abort(404));
        }
        let case = LegalCase::find_visible(user.id, ctx.firm.id, row.0).await?;
        if case.is_sealed {
            SealedCaseView::record(user.id, &case, "invoice_queue").await?;
        }
        parsed.push(id);
    }
    let input: DraftInput = request.parse()?;
    let month = input.competence_month.unwrap_or_else(|| {
        laravel::now()
            .in_tz("America/Sao_Paulo")
            .map(|d| format!("{}-01", &d.date().to_string()[..7]))
            .unwrap_or_default()
    });
    let _ = invoicing::create_draft(
        ctx.firm.id,
        client_id,
        &parsed,
        &month,
        input.public_body_payer.unwrap_or(false),
        input.client_is_company,
        input.free_text.as_deref(),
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
    let targets: EmitTargets = request.parse()?;
    let category_id = targets
        .category_id
        .as_ref()
        .and_then(Value::as_i64)
        .ok_or_else(|| field_error("category_id", "Selecione uma categoria de receita."))?;
    if !db::query!("SELECT id FROM finance_categories WHERE firm_id={ctx.firm.id} AND id={category_id}")
        .scalar::<i64>()
        .await?
        .is_some()
    {
        return Err(laravel::abort(404));
    }
    let input: EmitInput = request.parse()?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    invoicing::emit(
        ctx.firm.id,
        id,
        category_id,
        &input.due_on,
        input.issued_on.as_deref().unwrap_or(&today),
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
    let input: NsfeInput = request.parse()?;
    invoicing::update_nsfe(
        ctx.firm.id,
        id,
        input.nsfe_number.as_deref(),
        input.nsfe_issued_on.as_deref(),
        user.id,
    )
    .await?;
    Ok(Redirect::to(PATH))
}

async fn client_view(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let invoice=db::query!("SELECT id,status,invoice_number,issued_on::text AS issued_on,due_on::text AS due_on,competence_month::text AS competence_month,
        gross_cents::text,irrf_cents::text,csrf_cents::text,iss_cents::text,net_cents::text,nsfe_number,nsfe_issued_on::text,
        public_body_payer, (SELECT legal_form FROM firms WHERE id=invoices.firm_id)='autonomo_pf' AS autonomous,
        (SELECT tax_regime FROM firms WHERE id=invoices.firm_id)='simples_nacional' AS simples_nacional
        FROM invoices WHERE firm_id={ctx.firm.id} AND id={id} AND status IN ('emitida','cancelada')").select_as::<ClientInvoice>().await?.into_iter().next().ok_or_else(||laravel::abort(404))?;
    let items = db::query!(
        "SELECT ii.id,ii.description,ii.quantity_minutes,ii.amount_cents::text,
        CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END AS case_label,
        COALESCE(cfg.mask_rates,false) AS masked
        FROM invoice_items ii LEFT JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id
        LEFT JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id
        LEFT JOIN case_billing_configs cfg ON cfg.firm_id=lc.firm_id AND cfg.legal_case_id=lc.id
        WHERE ii.firm_id={ctx.firm.id} AND ii.invoice_id={id} ORDER BY ii.id"
    )
    .select_as::<(i64, String, Option<i32>, String, Option<String>, bool)>()
    .await?;
    let data = json!({"id":invoice.id,"status":invoice.status,"number":invoice.invoice_number,"issued_on":invoice.issued_on,"due_on":invoice.due_on,
        "competence_month":invoice.competence_month,"description":"","gross_cents":invoice.gross_cents,"irrf_cents":invoice.irrf_cents,"csrf_cents":invoice.csrf_cents,
        "iss_cents":invoice.iss_cents,"net_cents":invoice.net_cents,"nsfe_number":invoice.nsfe_number,"nsfe_issued_on":invoice.nsfe_issued_on,
        "public_body_payer":invoice.public_body_payer,"autonomous":invoice.autonomous,"simples_nacional":invoice.simples_nacional});
    let lines = items
        .into_iter()
        .map(|item| {
            json!({"description":item.1,"minutes":item.2,"amount_cents":item.3,
        "case_label":item.4,"masked":item.5})
        })
        .collect::<Vec<_>>();
    Ok(
        inertia::render("Erp/Finance/InvoiceClient", props! {invoice=>data,items=>lines})
            .without_ssr()
            .with_header("cache-control", "private, no-store"),
    )
}

fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = laravel::validation::InvalidInput::new();
    errors.add(field, message);
    errors.into()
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
    irrf_cents: String,
    csrf_cents: String,
    iss_cents: String,
    net_cents: String,
    nsfe_number: Option<String>,
    nsfe_issued_on: Option<String>,
    public_body_payer: bool,
    autonomous: bool,
    simples_nacional: bool,
}

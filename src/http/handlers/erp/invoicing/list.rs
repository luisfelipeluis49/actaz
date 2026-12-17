use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, LegalCase, SealedCaseView, User};
use crate::services::{finance, invoicing};
use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use super::field_error;

#[laravel::query]
struct InvoiceFilterTargets {
    status: Option<Value>,
    client_id: Option<Value>,
    month: Option<Value>,
}

pub(super) async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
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
            queue_visible.push(
                json!({"time_entry_id":row.time_entry_id,"client_id":row.client_id,"client_name":row.client_name,
                "case_label":row.case_label,"minutes":row.minutes,"band_code":row.band_code,
                "amount_cents":row.amount_cents}),
            );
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
            expense_queue.push(
                json!({"expense_id":row.expense_id,"client_id":row.client_id,"client_name":row.client_name,
                "case_label":if case.is_sealed {"Processo restrito"} else {row.case_label.as_str()},
                "incurred_on":row.incurred_on,"amount_cents":row.amount_cents}),
            );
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
    // Read-only withholding preview of each draft (#72): the same rules and inputs emission applies.
    let mut withholding_previews = std::collections::BTreeMap::<i64, invoicing::WithholdingPreview>::new();
    for invoice in invoices.iter().filter(|invoice| invoice.status == "rascunho") {
        if let Some(preview) = invoicing::preview_withholding(ctx.firm.id, invoice.id).await? {
            withholding_previews.insert(invoice.id, preview);
        }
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
        invoices=>invoices,drafts=>drafts,withholding_previews=>withholding_previews,categories=>categories,can_manage=>can_manage,can_add_manual=>can_add_manual,month=>month,filters=>filters,
        today=>now,legal_form=>fiscal.0,tax_regime=>fiscal.1,iss_retention_bps=>fiscal.2,iss_fixo=>fiscal.3},
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub(super) async fn export_csv(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    crate::services::export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;
    let (invoices, _) = filtered_invoices(ctx.firm.id, &request).await?;
    let row_count = invoices.len();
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
    crate::services::export_guard::record_export(ctx.firm.id, user.id, "invoicing_csv", row_count).await?;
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

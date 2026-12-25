use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, FirmPolicy, LegalCase, SealedCaseView, User};
use crate::services::{finance, invoicing, nfse};
use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;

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
    let (queue_visible, restricted) = time_queue_rows(&user, &ctx, can_manage).await?;
    let (expense_queue, restricted_expenses) = expense_queue_rows(&user, &ctx, can_manage).await?;
    let (invoices, filters) = filtered_invoices(ctx.firm.id, &request).await?;
    let (drafts, withholding_previews) = draft_details(&ctx, &invoices).await?;
    let can_add_manual = FinancePolicy::administer_accounts(&user, ctx.firm.id).await;
    let is_admin = FirmPolicy::manage_site_identity(&user, &ctx.firm).await;
    let categories = finance::categories(ctx.firm.id).await?;
    let fiscal = load_firm_fiscal(ctx.firm.id).await?;
    let iss = invoicing::iss_settings(ctx.firm.id).await?;
    let iss_options = invoicing::iss_rate_options(ctx.firm.id).await?;
    let nfse_bundle = load_nfse_props(&ctx.firm, &fiscal.0).await?;
    let notice = nfse::fee_tax_notice(ctx.firm.id).await?;
    let now = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    let month = format!("{}-01", &now[..7]);
    Ok(inertia::render(
        "Erp/Finance/Invoicing",
        props! {firm=>ctx.firm,queue=>queue_visible,restricted=>restricted,expense_queue=>expense_queue,restricted_expenses=>restricted_expenses,
        invoices=>invoices,drafts=>drafts,withholding_previews=>withholding_previews,categories=>categories,can_manage=>can_manage,can_add_manual=>can_add_manual,is_admin=>is_admin,month=>month,filters=>filters,
        today=>now,legal_form=>fiscal.0,tax_regime=>fiscal.1,iss_settings=>iss,iss_rate_options=>iss_options,
        nfse_settings=>nfse_bundle.settings,nfse_route=>nfse_bundle.route,nfse_cert_custody_enabled=>nfse_bundle.cert_custody_enabled,firm_certificates=>nfse_bundle.certificates,nfse_documents=>nfse_bundle.documents,nfse_test_documents=>nfse_bundle.test_documents,nfse_rules_start=>nfse_bundle.rules_start,nfse_production_notice=>nfse_bundle.production_notice,fee_tax_notice=>notice},
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

struct NfsePageProps {
    settings: nfse::FirmNfseSettings,
    route: nfse::ProviderRoute,
    cert_custody_enabled: bool,
    certificates: Vec<nfse::FirmCertificateSummary>,
    documents: BTreeMap<i64, nfse::NfseDocumentSummary>,
    test_documents: BTreeMap<i64, nfse::NfseDocumentSummary>,
    rules_start: &'static str,
    /// Why no real note can be issued yet, from the server's own switch.
    production_notice: Option<&'static str>,
}

async fn load_firm_fiscal(firm_id: i64) -> laravel::Result<(String, String)> {
    db::query!("SELECT legal_form,tax_regime FROM firms WHERE id={firm_id}")
        .select_one_as::<(String, String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn load_nfse_props(firm: &crate::models::Firm, legal_form: &str) -> laravel::Result<NfsePageProps> {
    let settings = nfse::get_settings(firm.id).await?;
    let route = settings.resolve_route(legal_form, nfse::SAO_PAULO_PROVIDER_AVAILABLE);
    let certificates = nfse::list_firm_certificates(firm.id).await?;
    let documents = nfse::latest_documents_by_invoice(firm.id).await?;
    let test_documents = nfse::latest_test_documents_by_invoice(firm.id).await?;
    Ok(NfsePageProps {
        settings,
        route,
        cert_custody_enabled: firm.nfse_cert_custody_enabled,
        certificates,
        documents,
        test_documents,
        rules_start: nfse::tax_start().await?.date(),
        production_notice: (!nfse::production_released(firm.id)).then_some(nfse::PRODUCTION_NOT_RELEASED_MESSAGE),
    })
}

/// Time entries waiting to be invoiced; entries on restricted cases are summarised per client.
async fn time_queue_rows(
    user: &User,
    ctx: &FirmContext,
    can_manage: bool,
) -> laravel::Result<(Vec<Value>, Vec<Value>)> {
    let queue = if can_manage {
        invoicing::queue(ctx.firm.id).await?
    } else {
        vec![]
    };
    let mut queue_visible = Vec::new();
    let mut restricted = BTreeMap::<i64, (String, usize, i128)>::new();
    for row in queue {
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
    let restricted = restricted
        .into_iter()
        .map(|(client_id, (client_name, count, amount))| {
            json!({
                "client_id":client_id,"client_name":client_name,"case_label":"Processo restrito","count":count,"amount_cents":amount.to_string()
            })
        })
        .collect::<Vec<_>>();
    Ok((queue_visible, restricted))
}

/// Expenses waiting to be invoiced, for managers only; restricted ones are summarised per client.
async fn expense_queue_rows(
    user: &User,
    ctx: &FirmContext,
    can_manage: bool,
) -> laravel::Result<(Vec<Value>, Vec<Value>)> {
    let mut expense_queue = Vec::new();
    let mut restricted_expenses = BTreeMap::<i64, (String, usize, i128)>::new();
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
            let case_label = if case.is_sealed {
                "Processo restrito"
            } else {
                row.case_label.as_str()
            };
            expense_queue.push(
                json!({"expense_id":row.expense_id,"client_id":row.client_id,"client_name":row.client_name,
                "case_label":case_label,
                "incurred_on":row.incurred_on,"amount_cents":row.amount_cents}),
            );
        }
    }
    Ok((expense_queue, restricted_expense_json(restricted_expenses)))
}

fn restricted_expense_json(groups: BTreeMap<i64, (String, usize, i128)>) -> Vec<Value> {
    groups
        .into_iter()
        .map(|(client_id, (client_name, count, amount))| {
            json!({
                "client_id":client_id,"client_name":client_name,"count":count,"amount_cents":amount.to_string()
            })
        })
        .collect()
}

/// Items and withholding preview of every draft invoice in the list.
async fn draft_details(
    ctx: &FirmContext,
    invoices: &[invoicing::InvoiceRow],
) -> laravel::Result<(
    BTreeMap<i64, Vec<invoicing::InvoiceItemRow>>,
    BTreeMap<i64, invoicing::WithholdingPreview>,
)> {
    let mut drafts = BTreeMap::<i64, Vec<invoicing::InvoiceItemRow>>::new();
    for invoice in invoices.iter().filter(|invoice| invoice.status == "rascunho") {
        drafts.insert(invoice.id, invoicing::draft_items(ctx.firm.id, invoice.id).await?);
    }
    // Read-only withholding preview of each draft (#72): the same rules and inputs emission applies.
    let mut withholding_previews = BTreeMap::<i64, invoicing::WithholdingPreview>::new();
    for invoice in invoices.iter().filter(|invoice| invoice.status == "rascunho") {
        if let Some(preview) = invoicing::preview_withholding(ctx.firm.id, invoice.id).await? {
            withholding_previews.insert(invoice.id, preview);
        }
    }
    Ok((drafts, withholding_previews))
}

/// Empty for a draft: its amounts are not final, and its net amount does not have the typed one yet.
fn issued_typed_amount(invoice: &invoicing::InvoiceRow) -> &str {
    let typed = invoice.typed_withheld_cents.as_deref();
    typed.filter(|_| invoice.status != "rascunho").unwrap_or_default()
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
    let mut csv=vec!["numero,cliente,status,emissao,vencimento,competencia,bruto_honorarios_centavos,reembolsos_centavos,irrf_centavos,csll_centavos,csrf_centavos,iss_centavos,total_a_receber_centavos,nsfe,tributos_federais_retidos_digitados_centavos".to_owned()];
    for invoice in invoices {
        csv.push(format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            crate::services::timesheets::csv_cell(invoice.invoice_number.as_deref().unwrap_or("Rascunho")),
            crate::services::timesheets::csv_cell(&invoice.client_name),
            crate::services::timesheets::csv_cell(&invoice.status),
            invoice.issued_on.as_deref().unwrap_or(""),
            invoice.due_on.as_deref().unwrap_or(""),
            invoice.competence_month,
            invoice.gross_cents,
            invoice.expense_cents,
            invoice.irrf_cents.as_deref().unwrap_or_default(),
            invoice.csll_cents.as_deref().unwrap_or_default(),
            invoice.csrf_cents,
            invoice.iss_cents,
            invoice.net_cents,
            crate::services::timesheets::csv_cell(invoice.nsfe_number.as_deref().unwrap_or("")),
            issued_typed_amount(&invoice)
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
    let client_id = client_filter(firm_id, targets.client_id.as_ref()).await?;
    let status = status_filter(targets.status)?;
    let month = month_filter(targets.month)?;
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

async fn client_filter(firm_id: i64, client_id: Option<&Value>) -> laravel::Result<Option<i64>> {
    let Some(value) = client_id else {
        return Ok(None);
    };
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
    Ok(Some(id))
}

fn status_filter(status: Option<Value>) -> laravel::Result<Option<String>> {
    let status = status
        .and_then(|value| value.as_str().map(str::to_owned))
        .filter(|value| !value.is_empty());
    if status
        .as_deref()
        .is_some_and(|value| !matches!(value, "rascunho" | "emitida" | "cancelada"))
    {
        return Err(field_error("status", "Selecione um status válido."));
    }
    Ok(status)
}

fn month_filter(month: Option<Value>) -> laravel::Result<Option<String>> {
    let month = month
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
    Ok(month)
}

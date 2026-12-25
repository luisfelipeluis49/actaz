use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, LegalCase, SealedCaseView, User};
use crate::services::invoicing::{self, PublicRule};
use laravel::auth::Authenticated;
use laravel::crypt::Encrypted;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

type ItemRow = (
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
);

pub(super) async fn client_view(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let document = client_document(&user, &ctx, id).await?;
    let data = invoice_data(
        &document.invoice,
        &document.description,
        document.total_minutes,
        &document.lines,
    );
    Ok(inertia::render(
        "Erp/Finance/InvoiceClient",
        props! {invoice=>data,items=>document.lines},
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

/// What the client may see of an issued or cancelled invoice, on screen and in the PDF.
pub(super) struct ClientDocument {
    pub(super) invoice: ClientInvoice,
    pub(super) description: String,
    pub(super) lines: Vec<Value>,
    pub(super) total_minutes: i64,
}

/// Loads the invoice for a member who may see finance, masks its lines, and records views of sealed cases.
pub(super) async fn client_document(user: &User, ctx: &FirmContext, id: i64) -> laravel::Result<ClientDocument> {
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let invoice = load_invoice(ctx, id).await?;
    let items = load_items(ctx, id).await?;
    let description = invoice_description(&invoice);
    let (lines, total_minutes) = collect_item_lines(user, ctx, items).await?;
    Ok(ClientDocument {
        invoice,
        description,
        lines,
        total_minutes,
    })
}

async fn load_invoice(ctx: &FirmContext, id: i64) -> laravel::Result<ClientInvoice> {
    let row = db::query!(
        "SELECT i.id,i.status,i.invoice_number,i.issued_on::text AS issued_on,i.due_on::text AS due_on,
         i.competence_month::text AS competence_month,i.gross_cents::text,i.expense_cents::text,
         CASE WHEN i.irrf_calculated THEN i.irrf_cents::text END AS irrf_cents,i.typed_withheld_cents::text,i.typed_withheld_kind,
         CASE WHEN i.contributions_calculated THEN i.csll_cents::text END AS csll_cents,i.csrf_cents::text,
         i.iss_cents::text,i.net_cents::text,i.nsfe_number,i.nsfe_issued_on::text,
         i.public_body_payer,i.withholding_rule,
         d.public_body_level,COALESCE(d.federal_state_company,false) AS federal_state_company,
         (SELECT legal_form FROM firms WHERE id=i.firm_id)='autonomo_pf' AS autonomous,
         (SELECT tax_regime FROM firms WHERE id=i.firm_id)='simples_nacional' AS simples_nacional
         FROM invoices i
         LEFT JOIN finance_contact_documents d
            ON d.firm_id=i.firm_id AND d.contact_id=i.client_contact_id AND d.document_kind='cnpj'
         WHERE i.firm_id={ctx.firm.id} AND i.id={id} AND i.status IN ('emitida','cancelada')"
    )
    .select_as::<StoredClientInvoice>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))?;
    let start = crate::services::nfse::tax_start().await?;
    Ok(ClientInvoice::from_stored(row, start))
}

async fn load_items(ctx: &FirmContext, id: i64) -> laravel::Result<Vec<ItemRow>> {
    db::query!(
        "SELECT ii.id,ii.kind,ii.description,ii.amount_cents,ii.legal_case_id_snapshot,ii.case_number_snapshot,
          ii.billing_mode_snapshot,ii.mask_rates_snapshot,ii.minutes_snapshot,ii.worked_on_snapshot::text,
          COALESCE((SELECT rb.name FROM rate_bands rb WHERE rb.firm_id=ii.firm_id AND rb.code=ii.band_code_snapshot),
            ii.band_code_snapshot),ii.rate_cents_snapshot::text,ii.member_name_snapshot
         FROM invoice_items ii WHERE ii.firm_id={ctx.firm.id} AND ii.invoice_id={id} ORDER BY ii.id"
    )
    .select_as::<ItemRow>()
    .await
}

fn invoice_description(invoice: &ClientInvoice) -> String {
    let reference = invoice
        .competence_month
        .get(5..7)
        .zip(invoice.competence_month.get(0..4))
        .map(|(month, year)| format!("{month}/{year}"))
        .unwrap_or_default();
    format!(
        "Honorários advocatícios — Fatura nº {} — Ref. {reference}",
        invoice.invoice_number.as_deref().unwrap_or("")
    )
}

/// Builds the sorted client-facing lines and the visible total minutes.
async fn collect_item_lines(user: &User, ctx: &FirmContext, items: Vec<ItemRow>) -> laravel::Result<(Vec<Value>, i64)> {
    let mut lines = Vec::<(i64, Value)>::new();
    let mut cases = BTreeMap::<i64, ClientCaseItems>::new();
    let mut total_minutes = 0_i64;
    for item in items {
        if item.1 == "manual" {
            lines.push(manual_line(&item));
        } else if item.1 == "despesa" {
            lines.push(expense_line(user, ctx, &item).await?);
        } else {
            total_minutes += time_item(user, ctx, item, &mut lines, &mut cases).await?;
        }
    }
    for (_, group) in cases {
        push_case_group(group, &mut lines);
    }
    lines.sort_by_key(|line| line.0);
    Ok((lines.into_iter().map(|line| line.1).collect(), total_minutes))
}

fn manual_line(item: &ItemRow) -> (i64, Value) {
    (
        item.0,
        json!({
            "kind":"manual",
            "description":item.2.as_str(),
            "minutes":null,
            "worked_on":null,
            "amount_cents":item.3.to_string(),
            "case_label":null,
            "masked":false,
            "band":null,
            "rate_cents":null,
            "member_name":null
        }),
    )
}

async fn expense_line(user: &User, ctx: &FirmContext, item: &ItemRow) -> laravel::Result<(i64, Value)> {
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
    Ok((
        item.0,
        json!({
            "kind":"despesa","description":"Reembolso de despesas","minutes":null,"worked_on":null,
            "amount_cents":if masked { Value::Null } else { Value::String(item.3.to_string()) },
            "case_label":if masked { Some("Processo restrito") } else { item.5.as_deref() },"masked":masked,
            "band":null,"rate_cents":null
        }),
    ))
}

/// Routes a time item into its case group (or a standalone line when it has no case).
/// Returns the minutes to add to the visible total.
async fn time_item(
    user: &User,
    ctx: &FirmContext,
    item: ItemRow,
    lines: &mut Vec<(i64, Value)>,
    cases: &mut BTreeMap<i64, ClientCaseItems>,
) -> laravel::Result<i64> {
    let (case_label, visible) = case_visibility(user, ctx, &item).await?;
    let minutes = item.8.unwrap_or_default();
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
            band: item.10.clone(),
            rate_cents: item.11.clone(),
            member_name,
        });
    } else {
        let mut line = json!({"kind":"tempo","description":"Serviços advocatícios","minutes":minutes,
            "worked_on":item.9,"amount_cents":item.3.to_string(),"case_label":case_label,"masked":false,
            "band":item.10,"rate_cents":item.11});
        line.as_object_mut().expect("item object").insert(
            "member_name".to_owned(),
            member_name.map(Value::String).unwrap_or(Value::Null),
        );
        lines.push((item.0, line));
    }
    Ok(if visible { i64::from(minutes) } else { 0 })
}

/// Returns the case label shown to the client and whether the case is visible to them.
async fn case_visibility(user: &User, ctx: &FirmContext, item: &ItemRow) -> laravel::Result<(Option<String>, bool)> {
    let Some(case_id) = item.4 else {
        return Ok((item.5.clone(), true));
    };
    if !LegalCase::can_view_id(user.id, ctx.firm.id, Some(case_id)).await? {
        return Ok((Some("Processo restrito".to_owned()), false));
    }
    let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    if case.is_sealed {
        SealedCaseView::record(user.id, &case, "invoice_client_view").await?;
    }
    Ok((item.5.clone(), true))
}

fn push_case_group(group: ClientCaseItems, lines: &mut Vec<(i64, Value)>) {
    if !group.masked && group.visible {
        push_visible_case(group, lines);
    } else if group.visible
        && group.masked
        && group.billing_mode == "por_hora"
        && group
            .lines
            .iter()
            .filter_map(|line| line.rate_cents.as_ref())
            .collect::<BTreeSet<_>>()
            .len()
            > 1
    {
        push_band_subtotals(group, lines);
    } else {
        push_masked_summary(group, lines);
    }
}

fn push_visible_case(group: ClientCaseItems, lines: &mut Vec<(i64, Value)>) {
    for line in group.lines {
        let mut item = json!({
            "kind":"tempo",
            "description":"Serviços advocatícios",
            "minutes":line.minutes,
            "worked_on":line.worked_on,
            "amount_cents":line.amount_cents.to_string(),
            "case_label":group.case_label,
            "masked":false,
            "band":line.band,
            "rate_cents":line.rate_cents
        });
        item.as_object_mut().expect("item object").insert(
            "member_name".to_owned(),
            line.member_name.map(Value::String).unwrap_or(Value::Null),
        );
        lines.push((line.item_id, item));
    }
}

/// Hourly case with several rates: one subtotal line per (band, rate) pair.
fn push_band_subtotals(group: ClientCaseItems, lines: &mut Vec<(i64, Value)>) {
    let mut subtotals = BTreeMap::<(String, i64), (i64, i64, i64)>::new();
    for line in group.lines {
        let band = line.band.unwrap_or_else(|| "Faixa".to_owned());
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
                "band":band,
                "rate_cents":rate.to_string()
            }),
        ));
    }
}

/// One summary line for a whole case; minutes are hidden when the case is not visible.
fn push_masked_summary(group: ClientCaseItems, lines: &mut Vec<(i64, Value)>) {
    let minutes = group.lines.iter().map(|line| i64::from(line.minutes)).sum::<i64>();
    let item_id = group.lines.first().map(|line| line.item_id).unwrap_or_default();
    lines.push((
        item_id,
        json!({"kind":"tempo","description":"Serviços advocatícios",
        "minutes":if group.visible { Value::from(minutes) } else { Value::Null },"worked_on":null,"amount_cents":null,
        "case_label":group.case_label,"masked":true,"band":null,"rate_cents":null}),
    ));
}

fn invoice_data(invoice: &ClientInvoice, description: &str, total_minutes: i64, lines: &[Value]) -> Value {
    json!({"id":invoice.id,"status":invoice.status,"number":invoice.invoice_number,"issued_on":invoice.issued_on,"due_on":invoice.due_on,
        "competence_month":invoice.competence_month,"description":description,"gross_cents":invoice.gross_cents,"expense_cents":invoice.expense_cents,"irrf_cents":invoice.irrf_cents,"csll_cents":invoice.csll_cents,
        "typed_withheld_cents":invoice.typed_withheld_cents,"typed_withheld_kind":invoice.typed_withheld_kind,"csrf_cents":invoice.csrf_cents,"iss_cents":invoice.iss_cents,"net_cents":invoice.net_cents,"nsfe_number":invoice.nsfe_number,"nsfe_issued_on":invoice.nsfe_issued_on,
        "public_body_payer":invoice.public_body_payer,"withholding_basis":invoice.withholding_basis(),"payer_notice":invoice.payer_notice(),"is_exempt":invoice.is_exempt(),"irrf_rate_bps":invoicing::irrf_rate_bps(invoice.rule),
        "legacy_tax_rules":invoice.legacy_tax_rules,"autonomous":invoice.autonomous,"simples_nacional":invoice.simples_nacional,
        "total_minutes":total_minutes,"has_free_text":lines.iter().any(|item| item["kind"] == "manual")})
}

#[derive(db::FromRow)]
struct StoredClientInvoice {
    id: i64,
    status: String,
    invoice_number: Option<String>,
    issued_on: Option<String>,
    due_on: Option<String>,
    competence_month: String,
    gross_cents: String,
    expense_cents: String,
    irrf_cents: Option<String>,
    typed_withheld_cents: Option<String>,
    typed_withheld_kind: Option<String>,
    csll_cents: Option<String>,
    csrf_cents: String,
    iss_cents: String,
    net_cents: String,
    nsfe_number: Option<String>,
    nsfe_issued_on: Option<String>,
    public_body_payer: bool,
    withholding_rule: Option<String>,
    public_body_level: Option<String>,
    federal_state_company: bool,
    autonomous: bool,
    simples_nacional: bool,
}

/// IN RFB 2.356/2026 replaces IN RFB 1.234/2012 from this day on (arts. 146 and 147).
const IN_2356_START: &str = "2027-01-01";

pub(super) struct ClientInvoice {
    pub(super) id: i64,
    pub(super) status: String,
    pub(super) invoice_number: Option<String>,
    pub(super) issued_on: Option<String>,
    pub(super) due_on: Option<String>,
    pub(super) competence_month: String,
    pub(super) gross_cents: String,
    pub(super) expense_cents: String,
    /// `None` when the typed amount replaces it.
    pub(super) irrf_cents: Option<String>,
    /// Federal taxes withheld by the client, typed by a person and never calculated.
    pub(super) typed_withheld_cents: Option<String>,
    /// What the typed amount stood for when the invoice was issued. The firm and the client can change later.
    pub(super) typed_withheld_kind: Option<String>,
    /// `None` when it was not calculated.
    pub(super) csll_cents: Option<String>,
    /// PIS, COFINS and CSLL together, only on invoices from before the new rules.
    pub(super) csrf_cents: String,
    pub(super) iss_cents: String,
    pub(super) net_cents: String,
    pub(super) nsfe_number: Option<String>,
    pub(super) nsfe_issued_on: Option<String>,
    /// A public body or a company of the Union, by the invoice or by the client's data of today.
    pub(super) public_body_payer: bool,
    /// The rule stored when the invoice was issued; the client's data never change it.
    pub(super) rule: Option<PublicRule>,
    /// True for invoices under the pre-2027 rules (4.65% CSRF or issued before `tax_start`).
    pub(super) legacy_tax_rules: bool,
    pub(super) autonomous: bool,
    pub(super) simples_nacional: bool,
}

impl ClientInvoice {
    fn from_stored(row: StoredClientInvoice, start: crate::services::nfse::TaxStart) -> Self {
        let public_body_payer = row.federal_state_company
            || invoicing::is_public_body_payer(row.public_body_payer, row.public_body_level.as_deref());
        let legacy_tax_rules =
            row.csrf_cents != "0" || row.issued_on.as_deref().is_some_and(|date| !start.covers(date));
        Self {
            id: row.id,
            status: row.status,
            invoice_number: row.invoice_number,
            issued_on: row.issued_on,
            due_on: row.due_on,
            competence_month: row.competence_month,
            gross_cents: row.gross_cents,
            expense_cents: row.expense_cents,
            irrf_cents: row.irrf_cents,
            typed_withheld_cents: row.typed_withheld_cents,
            typed_withheld_kind: row.typed_withheld_kind,
            csll_cents: row.csll_cents,
            csrf_cents: row.csrf_cents,
            iss_cents: row.iss_cents,
            net_cents: row.net_cents,
            nsfe_number: row.nsfe_number,
            nsfe_issued_on: row.nsfe_issued_on,
            public_body_payer,
            rule: row.withholding_rule.as_deref().and_then(PublicRule::from_code),
            legacy_tax_rules,
            autonomous: row.autonomous,
            simples_nacional: row.simples_nacional,
        }
    }

    /// The rule behind the amounts, when it is not the one of an ordinary company.
    pub(super) fn withholding_basis(&self) -> Option<&'static str> {
        let is_zero = |cents: &Option<String>| cents.as_deref() == Some("0");
        invoicing::rule_basis(self.rule, is_zero(&self.irrf_cents) && is_zero(&self.csll_cents))
    }

    /// Asks a public payer to check the withholding that ActaZ did not calculate by its rule.
    pub(super) fn payer_notice(&self) -> Option<&'static str> {
        if !self.public_body_payer || self.rule.is_some() {
            return None;
        }
        let under_old_rule = self.issued_on.as_deref().is_some_and(|date| date < IN_2356_START);
        Some(if under_old_rule {
            "Conferir retenções aplicáveis a órgão público pagador (IN RFB nº 1.234/2012)."
        } else {
            "Conferir retenções aplicáveis a órgão público pagador (IN RFB 2.356/2026)."
        })
    }

    /// Nobody withholds IRRF or CSLL from this firm, so the document has no line for them.
    pub(super) fn is_exempt(&self) -> bool {
        self.rule == Some(PublicRule::FirmInSimples)
    }

    pub(super) fn is_cancelled(&self) -> bool {
        self.status == "cancelada"
    }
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
    band: Option<String>,
    rate_cents: Option<String>,
    member_name: Option<String>,
}

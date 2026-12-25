use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, User};
use crate::services::finance::{self, ReceivingAccount};
use crate::services::invoicing::{self, InvoiceParties, PublicRule};
use crate::support::file_name::file_stem;

use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use super::client_lines::{Reader, collect_item_lines, load_items};
use super::portal::portal_choice;

pub(super) async fn client_view(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let document = member_document(&user, &ctx, id).await?;
    let portal = portal_choice(&user, ctx.firm.id, &document.invoice).await?;
    let data = invoice_data(&document);
    Ok(inertia::render(
        "Erp/Finance/InvoiceClient",
        props! {invoice=>data,items=>document.lines,parties=>document.parties,payment=>document.payment,
        pdf_url=>format!("{}/{id}/cliente.pdf", super::PATH),portal=>portal},
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

/// What the client may see of an issued or cancelled invoice, on screen and in the PDF.
pub(in crate::http::handlers) struct ClientDocument {
    pub(super) invoice: ClientInvoice,
    pub(in crate::http::handlers) parties: InvoiceParties,
    /// Where to pay; nothing for a cancelled invoice or a firm that has not chosen an account.
    pub(in crate::http::handlers) payment: Option<ReceivingAccount>,
    pub(super) description: String,
    pub(in crate::http::handlers) lines: Vec<Value>,
    pub(super) total_minutes: i64,
}

impl ClientDocument {
    /// The name of the PDF for the client: the number they read on it, never an id of the firm.
    pub(in crate::http::handlers) fn file_name(&self) -> String {
        let number = self.invoice.invoice_number.as_deref().unwrap_or_default();
        let stem = file_stem(&number.replace('/', "-"), "pdf");
        stem.map_or_else(|| "fatura.pdf".to_owned(), |stem| format!("fatura-{stem}.pdf"))
    }
}

/// The document for a member who may see finance.
pub(super) async fn member_document(user: &User, ctx: &FirmContext, id: i64) -> laravel::Result<ClientDocument> {
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    client_document(Reader::Member(user), ctx.firm.id, id).await
}

/// Loads the invoice, masks its lines for the reader, and records a member's views of sealed cases. The caller checks
/// that the reader may open this invoice.
pub(in crate::http::handlers) async fn client_document(
    reader: Reader<'_>,
    firm_id: i64,
    id: i64,
) -> laravel::Result<ClientDocument> {
    let invoice = load_invoice(firm_id, id).await?;
    let items = load_items(firm_id, id).await?;
    let description = invoice_description(&invoice);
    let (lines, total_minutes) = collect_item_lines(reader, firm_id, items).await?;
    let parties = invoicing::parties(firm_id, invoice.client_id).await?;
    let payment = match invoice.is_cancelled() {
        true => None,
        false => finance::receiving_account(firm_id).await?,
    };
    Ok(ClientDocument {
        invoice,
        parties,
        payment,
        description,
        lines,
        total_minutes,
    })
}

async fn load_invoice(firm_id: i64, id: i64) -> laravel::Result<ClientInvoice> {
    let row = db::query!(
        "SELECT i.id,i.client_contact_id AS client_id,i.status,i.invoice_number,i.issued_on::text AS issued_on,i.due_on::text AS due_on,
         i.competence_month::text AS competence_month,i.gross_cents::text,i.expense_cents::text,
         CASE WHEN i.irrf_calculated THEN i.irrf_cents::text END AS irrf_cents,i.typed_withheld_cents::text,i.typed_withheld_kind,
         CASE WHEN i.contributions_calculated THEN i.csll_cents::text END AS csll_cents,i.csrf_cents::text,
         i.iss_cents::text,i.net_cents::text,i.nsfe_number,i.nsfe_issued_on::text,
         i.withholding_rule,(SELECT legal_form FROM firms WHERE id=i.firm_id)='autonomo_pf' AS autonomous
         FROM invoices i
         WHERE i.firm_id={firm_id} AND i.id={id} AND i.status IN ('emitida','cancelada')"
    )
    .select_as::<StoredClientInvoice>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))?;
    let start = crate::services::nfse::tax_start().await?;
    Ok(ClientInvoice::from_stored(row, start))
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

/// The invoice as the page draws it. It has no id: the portal shows it too.
pub(in crate::http::handlers) fn invoice_data(document: &ClientDocument) -> Value {
    let ClientDocument {
        invoice,
        description,
        total_minutes,
        ..
    } = document;
    json!({"status":invoice.status,"number":invoice.invoice_number,"issued_on":invoice.issued_on,"due_on":invoice.due_on,
        "competence_month":invoice.competence_month,"description":description,"gross_cents":invoice.gross_cents,"expense_cents":invoice.expense_cents,"irrf_cents":invoice.irrf_cents,"csll_cents":invoice.csll_cents,
        "typed_withheld_cents":invoice.typed_withheld_cents,"typed_withheld_kind":invoice.typed_withheld_kind,"csrf_cents":invoice.csrf_cents,"iss_cents":invoice.iss_cents,"net_cents":invoice.net_cents,"nsfe_number":invoice.nsfe_number,"nsfe_issued_on":invoice.nsfe_issued_on,
        "withholding_basis":invoice.withholding_basis(),"is_exempt":invoice.is_exempt(),"irrf_rate_bps":invoicing::irrf_rate_bps(invoice.rule),
        "legacy_tax_rules":invoice.legacy_tax_rules,"autonomous":invoice.autonomous,"total_minutes":total_minutes})
}

#[derive(db::FromRow)]
struct StoredClientInvoice {
    id: i64,
    client_id: i64,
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
    withholding_rule: Option<String>,
    autonomous: bool,
}

pub(super) struct ClientInvoice {
    pub(super) id: i64,
    pub(super) client_id: i64,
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
    /// The rule stored when the invoice was issued; the client's data never change it.
    pub(super) rule: Option<PublicRule>,
    /// True for invoices under the pre-2027 rules (4.65% CSRF or issued before `tax_start`).
    pub(super) legacy_tax_rules: bool,
    pub(super) autonomous: bool,
}

impl ClientInvoice {
    fn from_stored(row: StoredClientInvoice, start: crate::services::nfse::TaxStart) -> Self {
        let legacy_tax_rules =
            row.csrf_cents != "0" || row.issued_on.as_deref().is_some_and(|date| !start.covers(date));
        Self {
            id: row.id,
            client_id: row.client_id,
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
            rule: row.withholding_rule.as_deref().and_then(PublicRule::from_code),
            legacy_tax_rules,
            autonomous: row.autonomous,
        }
    }

    /// The rule behind the amounts, when it is not the one of an ordinary company.
    pub(super) fn withholding_basis(&self) -> Option<&'static str> {
        let is_zero = |cents: &Option<String>| cents.as_deref() == Some("0");
        invoicing::rule_basis(self.rule, is_zero(&self.irrf_cents) && is_zero(&self.csll_cents))
    }

    /// Nobody withholds IRRF or CSLL from this firm, so the document has no line for them.
    pub(super) fn is_exempt(&self) -> bool {
        self.rule == Some(PublicRule::FirmInSimples)
    }

    pub(super) fn is_cancelled(&self) -> bool {
        self.status == "cancelada"
    }
}

//! The client's invoice as a PDF. It has the parties, the lines and the masking of the client view, and never a member's
//! name or a note of the firm.

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;
use crate::services::finance::ReceivingAccount;
use crate::services::invoicing::Party;
use crate::services::pdf::{self, Document, Html, PdfRenderer};
use crate::support::money::Money;
use laravel::auth::Authenticated;
use laravel::http::Download;
use laravel::prelude::*;
use serde_json::Value;

use super::client::{ClientDocument, ClientInvoice, member_document};

const CONTRIBUTIONS_NOT_CALCULATED: &str = "PIS, COFINS e CSLL não foram descontados nesta fatura. Se o pagamento estiver sujeito a essa retenção, o valor a pagar será menor.";

const STYLE: &str = "body{font-size:10.5pt;line-height:1.4}h1{text-align:left;font-size:18pt;margin:14pt 0 4pt}\
    .firm{border-bottom:2px solid #000;padding-bottom:8pt}.name{font-size:13pt;font-weight:bold}\
    .void{font-weight:bold;font-size:14pt;color:#a00000;margin:4pt 0}.note{border:1px solid #000;padding:6pt;margin:8pt 0}\
    .lines{font-size:9pt;table-layout:fixed}.n{text-align:right;padding-right:0}\
    .party{margin:8pt 0}.pay{margin-top:14pt;border:1px solid #000;padding:6pt 8pt;break-inside:avoid}.sum{width:60%;margin-left:40%;margin-top:12pt;break-inside:avoid}.total td{font-weight:bold}";

pub(super) async fn client_pdf(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    renderer: Inject<dyn PdfRenderer>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let document = member_document(&user, &ctx, id).await?;
    let bytes = draw_pdf(&*renderer, &document).await?;
    Ok(pdf_response(format!("fatura-{id}.pdf"), bytes))
}

pub(in crate::http::handlers) async fn draw_pdf(
    renderer: &dyn PdfRenderer,
    document: &ClientDocument,
) -> laravel::Result<Vec<u8>> {
    pdf::render(renderer, page(document)).await
}

pub(in crate::http::handlers) fn pdf_response(name: String, bytes: Vec<u8>) -> Response {
    Download::new(name, bytes)
        .content_type("application/pdf")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response()
}

fn page(document: &ClientDocument) -> Document {
    let invoice = &document.invoice;
    let label = if invoice.autonomous { "Recibo/RPA" } else { "Fatura" };
    let title = format!("{label} {}", invoice.invoice_number.as_deref().unwrap_or_default());
    let mut body = Html::new();
    header(&mut body, &document.parties.firm);
    heading(&mut body, document, &title);
    body.markup("<h2>Serviços</h2>");
    if document.total_minutes > 0 {
        body.markup("<p>")
            .text(&format!("Total de horas: {}", hours(document.total_minutes)))
            .markup("</p>");
    }
    services(&mut body, &document.lines);
    summary(&mut body, invoice);
    if let Some(account) = &document.payment {
        how_to_pay(&mut body, account, &document.parties.firm);
    }
    if let Some(number) = &invoice.nsfe_number {
        let issued = date(invoice.nsfe_issued_on.as_deref());
        body.markup("<p style=\"margin-top:12pt\">")
            .text(&format!("NFS-e nº {number}, de {issued}"))
            .markup("</p>");
    }
    Document {
        title,
        style: STYLE,
        body,
    }
}

fn header(body: &mut Html, firm: &Party) {
    body.markup("<div class=\"firm\"><p class=\"name\">")
        .text(&firm.name)
        .markup("</p>");
    for line in firm.document.iter().chain(&firm.contact) {
        body.markup("<p>").text(line).markup("</p>");
    }
    body.markup("</div>");
}

fn client(body: &mut Html, client: &Party) {
    body.markup("<div class=\"party\"><p>Cliente: <strong>")
        .text(&client.name)
        .markup("</strong></p>");
    if let Some(document) = &client.document {
        body.markup("<p>").text(document).markup("</p>");
    }
    body.markup("</div>");
}

fn how_to_pay(body: &mut Html, account: &ReceivingAccount, firm: &Party) {
    body.markup("<div class=\"pay\"><h2>Como pagar</h2>");
    let mut line = |text: String| {
        body.markup("<p>").text(&text).markup("</p>");
    };
    if let (Some(key), Some(kind)) = (&account.pix_key, account.pix_key_kind) {
        line(format!("PIX ({kind}): {key}"));
    }
    if let (Some(bank), Some(branch), Some(number)) = (&account.bank_code, &account.branch, &account.account_number) {
        line(format!("Banco {bank}, agência {branch}, conta {number}"));
    }
    line(format!("Titular: {}", firm.name));
    body.markup("</div>");
}

fn heading(body: &mut Html, document: &ClientDocument, title: &str) {
    let invoice = &document.invoice;
    body.markup("<h1>").text(title).markup("</h1>");
    if invoice.is_cancelled() {
        body.markup("<p class=\"void\">CANCELADA</p>");
    }
    client(body, &document.parties.client);
    let dates = format!(
        "Emissão: {}. Vencimento: {}.",
        date(invoice.issued_on.as_deref()),
        date(invoice.due_on.as_deref())
    );
    body.markup("<p>")
        .text(&document.description)
        .markup("</p><p>")
        .text(&dates)
        .markup("</p>");
    if let Some(about_payer) = invoice.withholding_basis() {
        body.markup("<p class=\"note\">").text(about_payer).markup("</p>");
    }
    if invoice.typed_withheld_kind.is_none() && invoice.csll_cents.is_none() {
        body.markup("<p class=\"note\">")
            .text(CONTRIBUTIONS_NOT_CALCULATED)
            .markup("</p>");
    }
    if invoice.autonomous {
        body.markup("<p class=\"note\">As retenções de IRPF e INSS, quando houver, são calculadas por quem paga.</p>");
    }
}

/// A table column: its heading, its width, whether it holds a number, and the text of a line in it.
type Column = (&'static str, &'static str, bool, fn(&Value) -> String);

fn text_of(value: &Value) -> String {
    value.as_str().unwrap_or("—").to_owned()
}

/// Dates, rates and hours have columns only when a line has them.
fn columns(with_time: bool) -> Vec<Column> {
    let mut columns: Vec<Column> = vec![
        ("Descrição", "30%", false, |line| text_of(&line["description"])),
        ("Processo", "20%", false, |line| text_of(&line["case_label"])),
    ];
    if with_time {
        columns.insert(0, ("Data", "12%", false, |line| date(line["worked_on"].as_str())));
        columns.push(("Faixa / tarifa", "15%", false, band));
        columns.push(("Horas", "8%", true, |line| {
            line["minutes"].as_i64().map_or("—".to_string(), hours)
        }));
    }
    columns.push(("Valor", "15%", true, |line| {
        line["amount_cents"].as_str().map_or("—".to_string(), money)
    }));
    columns
}

fn services(body: &mut Html, lines: &[Value]) {
    let columns = columns(lines.iter().any(|line| !line["minutes"].is_null()));
    body.markup("<table class=\"lines\"><thead><tr>");
    for (name, width, number, _) in &columns {
        body.markup(if *number {
            "<th class=\"n\" style=\"width:"
        } else {
            "<th style=\"width:"
        })
        .markup(width)
        .markup("\">")
        .markup(name)
        .markup("</th>");
    }
    body.markup("</tr></thead>");
    for line in lines {
        body.markup("<tr>");
        for (_, _, number, read) in &columns {
            body.markup(if *number { "<td class=\"n\">" } else { "<td>" })
                .text(&read(line))
                .markup("</td>");
        }
        body.markup("</tr>");
    }
    body.markup("</table>");
}

/// What a person typed as withheld, and that it was typed: it is never shown as calculated (#485).
fn typed_label(kind: Option<&str>) -> &'static str {
    match kind {
        Some("contribuicoes") => "PIS, COFINS e CSLL retidos (valor informado)",
        Some("recibo") => "IRPF e INSS retidos (valor informado)",
        Some("orgao_publico") => "Retido pelo órgão público (valor informado)",
        _ => "Tributos federais retidos (valor informado)",
    }
}

/// The fee, each amount withheld from it and the reimbursement; an amount that nobody calculated is `None`.
fn amount_rows(invoice: &ClientInvoice) -> [(&'static str, Option<String>); 7] {
    let less = |cents: &str| format!("− {}", money(cents));
    let old_contributions = (invoice.csrf_cents != "0").then(|| less(&invoice.csrf_cents));
    let csll = invoice
        .csll_cents
        .as_deref()
        .filter(|_| old_contributions.is_none() && !invoice.legacy_tax_rules && !invoice.is_exempt());
    let irrf = invoice.irrf_cents.as_deref().filter(|_| !invoice.is_exempt());
    let irrf_label = match invoice.rule {
        Some(_) => "IRRF retido (4,8%)",
        None => "IRRF retido (1,5%)",
    };
    [
        ("Honorários brutos", Some(money(&invoice.gross_cents))),
        (irrf_label, irrf.map(less)),
        ("CSLL retida (1%)", csll.map(less)),
        ("PIS, COFINS e CSLL retidos (4,65%)", old_contributions),
        (
            typed_label(invoice.typed_withheld_kind.as_deref()),
            invoice.typed_withheld_cents.as_deref().map(less),
        ),
        ("ISS retido", Some(less(&invoice.iss_cents))),
        ("Reembolso de despesas", Some(money(&invoice.expense_cents))),
    ]
}

fn summary(body: &mut Html, invoice: &ClientInvoice) {
    body.markup("<table class=\"sum\">");
    for (label, value) in amount_rows(invoice)
        .into_iter()
        .filter_map(|(label, value)| Some((label, value?)))
    {
        body.markup("<tr><td>")
            .text(label)
            .markup("</td><td class=\"n\">")
            .text(&value)
            .markup("</td></tr>");
    }
    let (label, value) = if invoice.is_cancelled() {
        ("Sem valor a receber — fatura cancelada", money("0"))
    } else {
        ("Valor líquido", money(&invoice.net_cents))
    };
    body.markup("<tr class=\"total\"><td>")
        .text(label)
        .markup("</td><td class=\"n\">")
        .text(&value);
    body.markup("</td></tr></table>");
}

fn band(line: &Value) -> String {
    let band = line["band"].as_str().unwrap_or("—");
    match line["rate_cents"].as_str() {
        Some(rate) => format!("{band}, {}/h", money(rate)),
        None => band.to_string(),
    }
}

fn money(cents: &str) -> String {
    cents
        .parse()
        .map_or("—".to_string(), |cents| Money::brl(cents).format_pt_br())
}

fn hours(minutes: i64) -> String {
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

/// `2027-02-01` as `01/02/2027`.
fn date(value: Option<&str>) -> String {
    value.map_or("—".to_string(), |value| {
        value.split('-').rev().collect::<Vec<_>>().join("/")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::invoicing::InvoiceParties;
    use serde_json::json;

    fn party(name: &str, document: &str, contact: &[&str]) -> Party {
        Party {
            name: name.to_string(),
            document: Some(document.to_string()),
            contact: contact.iter().map(|line| (*line).to_string()).collect(),
        }
    }

    fn invoice() -> ClientInvoice {
        let text = |value: &str| Some(value.to_string());
        ClientInvoice {
            id: 7,
            client_id: 3,
            status: "emitida".to_string(),
            invoice_number: text("2027/0007"),
            issued_on: text("2027-02-01"),
            due_on: text("2027-02-28"),
            competence_month: "2027-02-01".to_string(),
            gross_cents: "123456".to_string(),
            expense_cents: "0".to_string(),
            irrf_cents: text("1852"),
            typed_withheld_cents: None,
            typed_withheld_kind: None,
            csrf_cents: "0".to_string(),
            csll_cents: text("0"),
            iss_cents: "0".to_string(),
            net_cents: "121604".to_string(),
            nsfe_number: None,
            nsfe_issued_on: None,
            rule: None,
            legacy_tax_rules: false,
            autonomous: false,
        }
    }

    fn issued() -> ClientDocument {
        let text = |value: &str| Some(value.to_string());
        ClientDocument {
            parties: InvoiceParties {
                firm: party("Gonçalves & Cia <Advogados>", "CNPJ 11.222.333/0001-81", &["OAB 1"]),
                client: party("Cliente <Modelo>", "CPF 529.982.247-25", &[]),
            },
            payment: Some(ReceivingAccount {
                bank_code: text("001"),
                branch: text("1234-5"),
                account_number: text("998877"),
                pix_key: text("financeiro@exemplo.adv.br"),
                pix_key_kind: Some("e-mail"),
            }),
            invoice: invoice(),
            description: "Honorários advocatícios — Fatura nº 2027/0007 — Ref. 02/2027".to_string(),
            lines: vec![
                json!({"kind":"tempo","description":"Serviços advocatícios","minutes":95,"worked_on":"2027-01-15",
                    "amount_cents":"123456","case_label":"CN-1","band":"Sócio","rate_cents":"50000"}),
                json!({"kind":"tempo","description":"Serviços advocatícios","minutes":null,"worked_on":null,
                    "amount_cents":null,"case_label":"Processo restrito","band":null,"rate_cents":null}),
            ],
            total_minutes: 95,
        }
    }

    /// The words of the page in order, without the markup.
    fn printed(document: &ClientDocument) -> String {
        let page = page(document);
        let words = page
            .body
            .as_str()
            .split('<')
            .map(|part| part.split_once('>').map_or(part, |(_, text)| text));
        words.flat_map(str::split_whitespace).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn an_issued_invoice_names_both_sides_its_lines_and_where_to_pay() {
        let text = printed(&issued());
        for expected in [
            "Gonçalves &amp; Cia &lt;Advogados&gt; CNPJ 11.222.333/0001-81 OAB 1",
            "Cliente: Cliente &lt;Modelo&gt; CPF 529.982.247-25",
            "Como pagar PIX (e-mail): financeiro@exemplo.adv.br Banco 001, agência 1234-5, conta 998877 Titular:",
            "Fatura 2027/0007",
            "Emissão: 01/02/2027. Vencimento: 28/02/2027.",
            "Total de horas: 1:35",
            "15/01/2027",
            "Sócio, R$ 500,00/h",
            "Processo restrito — — —",
            "IRRF retido (1,5%) − R$ 18,52",
            "Valor líquido R$ 1.216,04",
        ] {
            assert!(text.contains(expected), "{expected:?} is missing from: {text}");
        }
        assert!(!text.contains("CANCELADA") && !text.contains("NFS-e"));
    }

    #[test]
    fn a_cancelled_receipt_owes_nothing() {
        let mut document = issued();
        document.invoice.status = "cancelada".to_string();
        document.invoice.autonomous = true;
        document.invoice.nsfe_number = Some("123".to_string());
        document.invoice.nsfe_issued_on = Some("2027-02-02".to_string());
        let text = printed(&document);
        for expected in [
            "Recibo/RPA 2027/0007 CANCELADA",
            "calculadas por quem paga",
            "Sem valor a receber — fatura cancelada R$ 0,00",
            "NFS-e nº 123, de 02/02/2027",
        ] {
            assert!(text.contains(expected), "{expected:?} is missing from: {text}");
        }
        assert!(!text.contains("Valor líquido"));
    }

    #[test]
    fn a_typed_amount_is_never_shown_as_calculated() {
        let mut document = issued();
        document.invoice.csll_cents = None;
        document.invoice.typed_withheld_cents = Some("46500".to_string());
        let mut print_as = |kind: &str| {
            document.invoice.typed_withheld_kind = Some(kind.to_string());
            document.invoice.irrf_cents = (kind == "contribuicoes").then(|| "1852".to_string());
            printed(&document)
        };
        // The kind alone decides: the firm of this old receipt is not autonomous any more.
        let (company, public_body, receipt) =
            (print_as("contribuicoes"), print_as("orgao_publico"), print_as("recibo"));
        for (text, label) in [
            (&company, "PIS, COFINS e CSLL retidos"),
            (&public_body, "Retido pelo órgão público"),
            (&receipt, "IRPF e INSS retidos"),
        ] {
            let row = format!("{label} (valor informado) − R$ 465,00");
            assert!(text.contains(&row) && !text.contains("CSLL retida"), "{text}");
            assert!(!text.contains("não foram descontados"), "{text}");
        }
        assert!(company.contains("IRRF retido (1,5%) − R$ 18,52"), "{company}");
        assert!(!public_body.contains("IRRF retido") && !receipt.contains("IRRF retido"));
    }

    #[test]
    fn a_fee_without_hours_has_no_empty_columns() {
        let mut document = issued();
        document.total_minutes = 0;
        document.lines = vec![
            json!({"kind":"honorario","description":"Honorários mensais — 02/2027","minutes":null,
            "worked_on":null,"amount_cents":"123456","case_label":"CN-1","band":null,"rate_cents":null}),
        ];
        let text = printed(&document);
        assert!(
            text.contains("Descrição Processo Valor Honorários mensais — 02/2027 CN-1 R$ 1.234,56"),
            "{text}"
        );
        assert!(!text.contains("Horas") && !text.contains("horas"), "{text}");
    }

    #[test]
    fn a_legacy_invoice_omits_csll() {
        let mut document = issued();
        document.invoice.legacy_tax_rules = true;
        document.invoice.csll_cents = Some("0".to_string());
        let text = printed(&document);
        assert!(!text.contains("CSLL retida"), "{text}");
    }

    /// Reminders for the firm that were printed for its client until #519.
    #[test]
    fn no_note_of_the_firm_is_printed() {
        let mut document = issued();
        document.invoice.autonomous = true;
        document.invoice.csll_cents = None;
        let text = printed(&document);
        for internal in [
            "Conferir",
            "Emitir",
            "Anexar",
            "registrar a NFS-e",
            "pelo sistema",
            "digitado",
        ] {
            assert!(!text.contains(internal), "{internal:?} is in: {text}");
        }
    }
}

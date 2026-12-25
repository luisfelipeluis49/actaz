//! The client's invoice as a PDF. It has the lines and the masking of the client view, and never a member's name.

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;
use crate::services::pdf::{self, Document, Html, PdfRenderer};
use crate::support::money::Money;
use laravel::auth::Authenticated;
use laravel::http::Download;
use laravel::prelude::*;
use serde_json::Value;

use super::client::{ClientDocument, ClientInvoice, client_document};

const CONTRIBUTIONS_NOT_CALCULATED: &str = "A retenção de PIS, COFINS e CSLL não está calculada nesta fatura. Se ela se aplicar ao pagamento, o valor líquido será menor.";

const TYPED_CONTRIBUTIONS: &str =
    "O valor retido de PIS, COFINS e CSLL foi digitado pelo escritório. Ele não foi calculado pelo sistema.";
const TYPED_PUBLIC_BODY: &str = "O valor retido pelo órgão público foi digitado pelo escritório e está no lugar do IRRF e da CSLL. Ele não foi calculado pelo sistema.";
const TYPED_RECEIPT: &str =
    "O valor retido de IRPF e INSS foi digitado pelo escritório. Ele não foi calculado pelo sistema.";

const STYLE: &str = "body{font-size:10.5pt;line-height:1.4}h1{text-align:left;font-size:18pt;margin:14pt 0 4pt}\
    .firm{border-bottom:2px solid #000;padding-bottom:8pt}.name{font-size:13pt;font-weight:bold}\
    .void{font-weight:bold;font-size:14pt;color:#a00000;margin:4pt 0}.note{border:1px solid #000;padding:6pt;margin:8pt 0}\
    .lines{font-size:9pt;table-layout:fixed}.n{text-align:right;padding-right:0}\
    .sum{width:60%;margin-left:40%;margin-top:12pt;break-inside:avoid}.total td{font-weight:bold}";

pub(super) async fn client_pdf(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    renderer: Inject<dyn PdfRenderer>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let document = client_document(&user, &ctx, id).await?;
    let firm = &ctx.firm;
    let contact = [&firm.oab_registration, &firm.address, &firm.phone];
    let letterhead: Vec<&str> = std::iter::once(firm.name.as_str())
        .chain(contact.into_iter().flatten().map(String::as_str))
        .collect();
    let bytes = pdf::render(&*renderer, page(&letterhead, &document)).await?;
    Ok(Download::new(format!("fatura-{id}.pdf"), bytes)
        .content_type("application/pdf")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response())
}

/// `letterhead` is the firm's name, then its contact lines.
fn page(letterhead: &[&str], document: &ClientDocument) -> Document {
    let invoice = &document.invoice;
    let label = if invoice.autonomous { "Recibo/RPA" } else { "Fatura" };
    let title = format!("{label} {}", invoice.invoice_number.as_deref().unwrap_or_default());
    let mut body = Html::new();
    header(&mut body, letterhead);
    heading(&mut body, document, &title);
    body.markup("<h2>Serviços</h2><p>")
        .text(&format!("Total de horas: {}", hours(document.total_minutes)))
        .markup("</p>");
    services(&mut body, &document.lines);
    summary(&mut body, invoice);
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

fn header(body: &mut Html, letterhead: &[&str]) {
    body.markup("<div class=\"firm\">");
    for (at, line) in letterhead.iter().filter(|line| !line.trim().is_empty()).enumerate() {
        body.markup(if at == 0 { "<p class=\"name\">" } else { "<p>" })
            .text(line)
            .markup("</p>");
    }
    body.markup("</div>");
}

fn heading(body: &mut Html, document: &ClientDocument, title: &str) {
    let invoice = &document.invoice;
    body.markup("<h1>").text(title).markup("</h1>");
    if invoice.is_cancelled() {
        body.markup("<p class=\"void\">CANCELADA</p>");
    }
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
    let calculated = invoice.withholding_notes();
    for note in &calculated {
        body.markup("<p class=\"note\">").text(note).markup("</p>");
    }
    if invoice.public_body_payer && calculated.is_empty() {
        let notice = if invoice.legacy_tax_rules {
            "Conferir retenções aplicáveis a órgão público pagador (IN RFB nº 1.234/2012)."
        } else {
            "Conferir retenções aplicáveis a órgão público pagador (IN RFB 2.356/2026)."
        };
        body.markup("<p class=\"note\">").text(notice).markup("</p>");
    }
    if let Some(notice) = contributions_notice(invoice) {
        body.markup("<p class=\"note\">").text(notice).markup("</p>");
    }
    if invoice.autonomous {
        body.markup("<p class=\"note\">Retenções de IRPF/INSS calculadas pelo tomador.</p>");
    }
}

/// Where the federal withholding came from, when ActaZ did not calculate it.
fn contributions_notice(invoice: &ClientInvoice) -> Option<&'static str> {
    match invoice.typed_withheld_kind.as_deref() {
        None => invoice.csll_cents.is_none().then_some(CONTRIBUTIONS_NOT_CALCULATED),
        Some("contribuicoes") => Some(TYPED_CONTRIBUTIONS),
        Some("recibo") => Some(TYPED_RECEIPT),
        Some(_) => Some(TYPED_PUBLIC_BODY),
    }
}

fn services(body: &mut Html, lines: &[Value]) {
    body.markup(
        "<table class=\"lines\"><thead><tr><th style=\"width:12%\">Data</th><th style=\"width:22%\">Descrição</th>\
         <th style=\"width:26%\">Processo</th><th style=\"width:17%\">Faixa / tarifa</th>\
         <th class=\"n\" style=\"width:8%\">Horas</th><th class=\"n\" style=\"width:15%\">Valor</th></tr></thead>",
    );
    for line in lines {
        body.markup("<tr><td>").text(&date(line["worked_on"].as_str()));
        body.markup("</td><td>")
            .text(line["description"].as_str().unwrap_or_default());
        body.markup("</td><td>")
            .text(line["case_label"].as_str().unwrap_or("—"));
        body.markup("</td><td>").text(&band(line));
        body.markup("</td><td class=\"n\">")
            .text(&line["minutes"].as_i64().map_or("—".to_string(), hours));
        body.markup("</td><td class=\"n\">")
            .text(&line["amount_cents"].as_str().map_or("—".to_string(), money));
        body.markup("</td></tr>");
    }
    body.markup("</table>");
}

/// The fee, each amount withheld from it and the reimbursement; an amount that nobody calculated is `None`.
fn amount_rows(invoice: &ClientInvoice) -> [(&'static str, Option<String>); 7] {
    let less = |cents: &str| format!("− {}", money(cents));
    let old_contributions = (invoice.csrf_cents != "0").then(|| less(&invoice.csrf_cents));
    let csll = invoice
        .csll_cents
        .as_deref()
        .filter(|_| old_contributions.is_none() && !invoice.legacy_tax_rules);
    let irrf_label = match invoice.rule {
        Some(_) => "IRRF retido (4,8%)",
        None => "IRRF retido (1,5%)",
    };
    [
        ("Honorários brutos", Some(money(&invoice.gross_cents))),
        (irrf_label, invoice.irrf_cents.as_deref().map(less)),
        ("CSLL retida (1%)", csll.map(less)),
        ("PIS, COFINS e CSLL retidos (4,65%)", old_contributions),
        (
            "Tributos federais retidos (valor digitado)",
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
    use serde_json::json;

    fn issued() -> ClientDocument {
        let text = |value: &str| Some(value.to_string());
        ClientDocument {
            invoice: ClientInvoice {
                id: 7,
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
                public_body_payer: false,
                rule: None,
                legacy_tax_rules: false,
                autonomous: false,
                simples_nacional: false,
            },
            description: "Honorários advocatícios — Fatura nº 2027/0007 — Ref. 02/2027".to_string(),
            lines: vec![
                json!({"kind":"tempo","description":"Serviços advocatícios","minutes":95,"worked_on":"2027-01-15",
                    "amount_cents":"123456","case_label":"CN-1","band":"Sócio","rate_cents":"50000",
                    "member_name":"Integrante Reservado"}),
                json!({"kind":"tempo","description":"Serviços advocatícios","minutes":null,"worked_on":null,
                    "amount_cents":null,"case_label":"Processo restrito","band":null,"rate_cents":null}),
            ],
            total_minutes: 95,
        }
    }

    /// The words of the page in order, without the markup.
    fn printed(document: &ClientDocument) -> String {
        let page = page(&["Gonçalves & Cia <Advogados>", "OAB 1"], document);
        let words = page
            .body
            .as_str()
            .split('<')
            .map(|part| part.split_once('>').map_or(part, |(_, text)| text));
        words.flat_map(str::split_whitespace).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn an_issued_invoice_has_its_lines_and_totals_but_no_member() {
        let text = printed(&issued());
        for expected in [
            "Gonçalves &amp; Cia &lt;Advogados&gt; OAB 1",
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
        assert!(!text.contains("Reservado") && !text.contains("CANCELADA") && !text.contains("NFS-e"));
    }

    #[test]
    fn a_cancelled_receipt_owes_nothing() {
        let mut document = issued();
        document.invoice.status = "cancelada".to_string();
        document.invoice.autonomous = true;
        document.invoice.public_body_payer = true;
        document.invoice.nsfe_number = Some("123".to_string());
        document.invoice.nsfe_issued_on = Some("2027-02-02".to_string());
        let text = printed(&document);
        for expected in [
            "Recibo/RPA 2027/0007 CANCELADA",
            "órgão público pagador",
            "calculadas pelo tomador",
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
        for text in [&company, &public_body, &receipt] {
            assert!(
                text.contains("Tributos federais retidos (valor digitado) − R$ 465,00")
                    && text.contains("digitado pelo escritório"),
                "{text}"
            );
            assert!(
                !text.contains("não está calculada") && !text.contains("CSLL retida"),
                "{text}"
            );
        }
        assert!(company.contains("IRRF retido (1,5%) − R$ 18,52"), "{company}");
        assert!(public_body.contains("no lugar do IRRF e da CSLL") && !public_body.contains("IRRF retido"));
        assert!(
            receipt.contains("IRPF e INSS") && !receipt.contains("IRRF retido") && !receipt.contains("órgão público"),
            "{receipt}"
        );
    }

    #[test]
    fn a_legacy_invoice_omits_csll_and_keeps_in_1234() {
        let mut document = issued();
        document.invoice.legacy_tax_rules = true;
        document.invoice.public_body_payer = true;
        document.invoice.csrf_cents = "0".to_string();
        document.invoice.csll_cents = Some("0".to_string());
        let text = printed(&document);
        assert!(text.contains("IN RFB nº 1.234/2012"), "{text}");
        assert!(!text.contains("IN RFB 2.356/2026"), "{text}");
        assert!(!text.contains("CSLL retida"), "{text}");
    }
}

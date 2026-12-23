//! Printable DANFSe document builder for ActaZ's PDF service (`src/services/pdf`, ADR 0088) (#439, ADR 0086).
//!
//! Because the official ADN DANFSe PDF API was suspended on 2026-08-03 (NT 008 v1.03.01 §1),
//! ActaZ builds a PDF/A-2b-safe document via `Html` respecting all five `lambda-pdf` 0.8.7 limits:
//! no `<thead>`, no `position: fixed`, no `nowrap`, no `text-indent`, fixed table layout with
//! explicit column widths, and every dynamic value passed through `Html::text`. Since engine 0.8.7
//! draws text and tables only, the official public verification URL is printed in place of a QR code.

use crate::services::pdf::{Document, Html};
use crate::support::br_documents::format_cnpj;
use crate::support::money::Money;

use super::provider::NfseEnvironment;

const DANFSE_STYLE: &str = "body{font-size:10pt;line-height:1.4}\
    h1{text-align:left;font-size:15pt;margin:0 0 4pt}\
    h2{font-size:11pt;margin:12pt 0 4pt;border-bottom:1px solid #444;padding-bottom:2pt}\
    .sub{font-size:9pt;color:#444;margin-bottom:8pt}\
    .banner{border:1px solid #000;padding:6pt;font-weight:bold;text-align:center;margin:6pt 0}\
    .danger{color:#a00000;border-color:#a00000}\
    .kv{table-layout:fixed;font-size:9.5pt}\
    .kv th{width:34%;font-weight:bold}\
    .kv td{width:66%}\
    .money{table-layout:fixed;font-size:9.5pt}\
    .money th{width:65%;font-weight:normal}\
    .money td{width:35%;text-align:right;padding-right:0}\
    .total th,.total td{font-weight:bold;border-top:1px solid #000}\
    .desc{border:1px solid #999;padding:6pt;margin:4pt 0}\
    .foot{font-size:8.5pt;color:#444;margin-top:12pt}";

/// Amounts of a national note. CBS and IBS come on top of the service value, and the client pays their sum less what
/// it withholds.
#[derive(Clone, Copy, Debug)]
pub struct NoteAmounts {
    pub service_cents: i64,
    pub cbs_cents: i64,
    pub ibs_cents: i64,
    /// Withheld by the client.
    pub iss_cents: i64,
    /// Withheld by the client.
    pub irrf_cents: i64,
    /// Withheld by the client.
    pub csll_cents: i64,
}

impl NoteAmounts {
    const fn total_cents(&self) -> i64 {
        self.service_cents + self.cbs_cents + self.ibs_cents
    }
}

/// All fields rendered onto the printable DANFSe document.
#[derive(Clone, Debug)]
pub struct DanfseView {
    pub environment: NfseEnvironment,
    pub status: String,
    pub nfse_number: String,
    pub access_key: String,
    pub dps_id: String,
    pub issued_on_br: String,
    pub competence_br: String,
    pub issuer_name: String,
    pub issuer_cnpj: String,
    pub issuer_im: Option<String>,
    pub municipality_ibge: String,
    pub taker_name: String,
    pub taker_document: String,
    pub service_code: String,
    pub service_description: String,
    pub amounts: NoteAmounts,
    pub tax_regime_label: String,
    pub iss_fixo: bool,
    /// Approximate total taxes as the note states them (Lei 12.741/2012).
    pub total_taxes: String,
    /// Fee net of the invoice, when known; used to show a 1–2 cent rounding note without altering XML amounts.
    pub invoice_net_cents: Option<i64>,
}

/// Builds a `pdf::Document` ready for `crate::services::pdf::render(&*renderer, doc)`.
pub fn build_danfse_pdf_document(view: &DanfseView) -> Document {
    let mut body = Html::new();
    append_header_and_banners(&mut body, view);
    append_identification_table(&mut body, view);
    append_parties_tables(&mut body, view);
    append_service_and_totals(&mut body, view);
    body.markup("<p class=\"foot\">Tributos aproximados (Lei nº 12.741/2012): ")
        .text(&view.total_taxes)
        .markup("</p>");
    Document {
        title: format!("DANFSe nº {}", view.nfse_number),
        style: DANFSE_STYLE,
        body,
    }
}

fn verification_url(view: &DanfseView) -> String {
    let host = match view.environment {
        NfseEnvironment::Homologacao => "https://www.producaorestrita.nfse.gov.br",
        NfseEnvironment::Producao => "https://www.nfse.gov.br",
    };
    if view.access_key.is_empty() {
        format!("{host}/ConsultaPublica/")
    } else {
        format!("{host}/ConsultaPublica/?tpc=1&chave={}", view.access_key)
    }
}

fn append_header_and_banners(body: &mut Html, view: &DanfseView) {
    body.markup("<h1>DANFSe — Documento Auxiliar da NFS-e nº ")
        .text(&view.nfse_number)
        .markup("</h1><p class=\"sub\">Padrão Nacional (NT SE/CGNFS-e nº 008 v1.03.01)</p>");
    if view.environment == NfseEnvironment::Homologacao {
        body.markup(
            "<p class=\"banner\">SEM VALOR FISCAL — NFS-e SEM VALIDADE JURÍDICA (Ambiente de Homologação / Testes)</p>",
        );
    }
    if view.status == "cancelada" {
        body.markup("<p class=\"banner danger\">DOCUMENTO CANCELADO NA AUTORIDADE FISCAL</p>");
    }
    if view.status == "cancelando" {
        body.markup("<p class=\"banner danger\">CANCELAMENTO EM PROCESSAMENTO — CONSULTE A AUTORIDADE FISCAL</p>");
    }
}

fn append_identification_table(body: &mut Html, view: &DanfseView) {
    let url = verification_url(view);
    body.markup("<h2>Identificação da NFS-e</h2><table class=\"kv\">");
    kv_row(body, "Número da NFS-e", &view.nfse_number);
    kv_row(body, "Chave de acesso", &view.access_key);
    kv_row(body, "Identificador DPS", &view.dps_id);
    kv_row(body, "Data de emissão", &view.issued_on_br);
    kv_row(body, "Competência", &view.competence_br);
    kv_row(body, "Consulta pública (autenticidade)", &url);
    body.markup("</table>");
}

fn append_parties_tables(body: &mut Html, view: &DanfseView) {
    let iss_note = if view.iss_fixo {
        "Sociedade de Profissionais — ISS fixo (sem retenção na fonte)"
    } else {
        "Tributação municipal padrão"
    };
    body.markup("<h2>Prestador de serviços</h2><table class=\"kv\">");
    kv_row(body, "Razão social", &view.issuer_name);
    kv_row(body, "CNPJ", &format_cnpj(&view.issuer_cnpj));
    kv_row(body, "Inscrição Municipal", view.issuer_im.as_deref().unwrap_or("—"));
    kv_row(body, "Município (IBGE)", &view.municipality_ibge);
    kv_row(body, "Regime tributário", &view.tax_regime_label);
    kv_row(body, "ISSQN", iss_note);
    body.markup("</table><h2>Tomador de serviços</h2><table class=\"kv\">");
    kv_row(body, "Nome / Razão social", &view.taker_name);
    kv_row(body, "CPF / CNPJ", &view.taker_document);
    body.markup("</table>");
}

fn append_service_and_totals(body: &mut Html, view: &DanfseView) {
    body.markup("<h2>Serviço prestado</h2><p><strong>Código de tributação: </strong>")
        .text(&view.service_code)
        .markup("</p><p class=\"desc\">")
        .text(&view.service_description)
        .markup("</p><h2>Valores e tributos</h2><table class=\"money\">");
    let amounts = &view.amounts;
    money_row(body, "Valor dos serviços", amounts.service_cents, false);
    money_row(body, "CBS", amounts.cbs_cents, false);
    money_row(body, "IBS", amounts.ibs_cents, false);
    money_row(body, "Total com CBS e IBS (honorários)", amounts.total_cents(), true);
    money_row(body, "ISS retido", amounts.iss_cents, false);
    money_row(body, "IRRF retido", amounts.irrf_cents, false);
    money_row(body, "CSLL retida", amounts.csll_cents, false);
    let payable = amounts.total_cents() - amounts.iss_cents - amounts.irrf_cents - amounts.csll_cents;
    money_row(body, "Valor a pagar", payable, true);
    body.markup("</table>");
    append_rounding_note(body, payable, view.invoice_net_cents);
}

fn append_rounding_note(body: &mut Html, note_payable: i64, invoice_net: Option<i64>) {
    let Some(invoice_net) = invoice_net.filter(|&net| net != note_payable) else {
        return;
    };
    let diff = invoice_net.abs_diff(note_payable);
    if diff > 2 {
        return;
    }
    body.markup("<p class=\"foot\">Diferença de arredondamento de ")
        .text(&Money::brl(diff as i64).format_pt_br())
        .markup(" em relação à fatura (valor líquido a pagar na fatura: ")
        .text(&Money::brl(invoice_net).format_pt_br())
        .markup(").</p>");
}

fn kv_row(body: &mut Html, label: &'static str, value: &str) {
    body.markup("<tr><th>")
        .markup(label)
        .markup("</th><td>")
        .text(value)
        .markup("</td></tr>");
}

fn money_row(body: &mut Html, label: &'static str, cents: i64, total: bool) {
    body.markup(if total { "<tr class=\"total\"><th>" } else { "<tr><th>" })
        .markup(label)
        .markup("</th><td>")
        .text(&Money::brl(cents).format_pt_br())
        .markup("</td></tr>");
}

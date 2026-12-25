//! Printable summary of a São Paulo note for the client. It is not the city's own document: the city
//! prints that one in its portal, from the note number and the verification code.

use roxmltree::{Document as XmlDocument, Node};

use crate::services::nfse::contract::PrintableSource;
use crate::services::nfse::note_verify::parse_decimal_cents;
use crate::services::pdf::{Document, Html};
use crate::support::br_documents::format_cnpj;
use crate::support::money::Money;

use super::note::{charged_cents, party_document};
use super::replies::{child_text, children};

const STYLE: &str = "h1{text-align:left;font-size:15pt;margin:0 0 4pt}\
    h2{font-size:11pt;margin:12pt 0 4pt;border-bottom:1px solid #444;padding-bottom:2pt}\
    .banner{border:1px solid #a00000;color:#a00000;padding:6pt;font-weight:bold;text-align:center;margin:6pt 0}\
    .kv{table-layout:fixed;font-size:9.5pt}\
    .kv th{width:34%;font-weight:bold}\
    .kv td{width:66%}\
    .desc{border:1px solid #999;padding:6pt;margin:4pt 0}\
    .foot{font-size:8.5pt;color:#444;margin-top:12pt}";

pub(super) fn build(source: &PrintableSource<'_>) -> Result<Document, String> {
    let doc = XmlDocument::parse(source.xml).map_err(|_| "O XML da nota está ilegível.".to_owned())?;
    let note = doc.root_element();
    let key = children(note, "ChaveNFe")
        .next()
        .ok_or_else(|| "O XML não é de uma nota da prefeitura de São Paulo.".to_owned())?;
    let number = child_text(key, "NumeroNFe").or(source.nfse_number).unwrap_or("—");
    let mut body = Html::new();
    body.markup("<h1>NFS-e da Prefeitura de São Paulo nº ")
        .text(number)
        .markup("</h1>");
    append_status(&mut body, source.status);
    append_identification(&mut body, note, key);
    append_parties(&mut body, note, source);
    append_service(&mut body, note)?;
    body.markup("<p class=\"foot\">Resumo gerado pelo ActaZ a partir do XML da nota. O valor cobrado já inclui ISS, CBS e IBS. Para conferir a nota, use o número e o código de verificação no portal da Prefeitura de São Paulo.</p>");
    Ok(Document {
        title: format!("NFS-e nº {number}"),
        style: STYLE,
        body,
    })
}

fn append_status(body: &mut Html, status: &str) {
    match status {
        "cancelada" => body.markup("<p class=\"banner\">NOTA CANCELADA</p>"),
        "cancelando" => body.markup("<p class=\"banner\">CANCELAMENTO AINDA NÃO CONFIRMADO PELA PREFEITURA</p>"),
        _ => body,
    };
}

fn append_identification(body: &mut Html, note: Node<'_, '_>, key: Node<'_, '_>) {
    body.markup("<h2>Nota</h2><table class=\"kv\">");
    row(body, "Número", child_text(key, "NumeroNFe"));
    row(body, "Código de verificação", child_text(key, "CodigoVerificacao"));
    row(body, "Chave nacional", child_text(key, "ChaveNotaNacional"));
    row(
        body,
        "Emissão",
        child_text(note, "DataEmissaoNFe").map(br_date).as_deref(),
    );
    row(
        body,
        "Data do serviço",
        child_text(note, "DataFatoGeradorNFe").map(br_date).as_deref(),
    );
    if let Some(rps) = children(note, "ChaveRPS").next() {
        let series = child_text(rps, "SerieRPS").unwrap_or("—");
        let number = child_text(rps, "NumeroRPS").unwrap_or("—");
        row(body, "RPS", Some(&format!("série {series}, número {number}")));
    }
    body.markup("</table>");
}

fn append_parties(body: &mut Html, note: Node<'_, '_>, source: &PrintableSource<'_>) {
    let issuer = child_text(note, "RazaoSocialPrestador").unwrap_or(source.fallback_issuer_name);
    let registration = children(note, "ChaveNFe")
        .next()
        .and_then(|key| child_text(key, "InscricaoPrestador"));
    body.markup("<h2>Prestador</h2><table class=\"kv\">");
    row(body, "Nome", Some(issuer));
    row(
        body,
        "CNPJ",
        party_document(note, "CPFCNPJPrestador").map(format_document).as_deref(),
    );
    row(body, "Inscrição Municipal (CCM)", registration);
    let taker = child_text(note, "RazaoSocialTomador").unwrap_or(source.fallback_taker_name);
    body.markup("</table><h2>Tomador</h2><table class=\"kv\">");
    row(body, "Nome", Some(taker));
    row(
        body,
        "CPF ou CNPJ",
        party_document(note, "CPFCNPJTomador").map(format_document).as_deref(),
    );
    body.markup("</table>");
}

fn append_service(body: &mut Html, note: Node<'_, '_>) -> Result<(), String> {
    let total = charged_cents(note).ok_or_else(|| "O XML da nota não traz o valor.".to_owned())?;
    body.markup("<h2>Serviço</h2>");
    for line in child_text(note, "Discriminacao").unwrap_or("—").split('|') {
        body.markup("<p class=\"desc\">").text(line).markup("</p>");
    }
    body.markup("<table class=\"kv\">");
    row(body, "Código do serviço", child_text(note, "CodigoServico"));
    row(body, "Valor cobrado", Some(&Money::brl(total).format_pt_br()));
    row(body, "ISS", money(note, "ValorISS").as_deref());
    // The amounts of the city, which may differ from the ones of the preview.
    if let Some(taxes) = children(note, "RetornoComplementarIBSCBS").next() {
        row(body, "CBS", money(taxes, "ValorCBS").as_deref());
        row(body, "IBS", money(taxes, "ValorIBS").as_deref());
    }
    let retained = child_text(note, "ISSRetido").map(|raw| if raw == "true" { "Sim" } else { "Não" });
    row(body, "ISS retido pelo tomador", retained);
    row(body, "IRRF retido", money(note, "ValorIR").as_deref());
    row(body, "CSLL retida", money(note, "ValorCSLL").as_deref());
    body.markup("</table>");
    Ok(())
}

fn money(note: Node<'_, '_>, field: &str) -> Option<String> {
    let cents = child_text(note, field).and_then(parse_decimal_cents)?;
    Some(Money::brl(cents).format_pt_br())
}

fn br_date(raw: &str) -> String {
    match (raw.get(..4), raw.get(5..7), raw.get(8..10)) {
        (Some(year), Some(month), Some(day)) => format!("{day}/{month}/{year}"),
        _ => raw.to_owned(),
    }
}

fn format_document(raw: &str) -> String {
    match raw.len() {
        14 => format_cnpj(raw),
        11 if raw.is_ascii() => format!("{}.{}.{}-{}", &raw[..3], &raw[3..6], &raw[6..9], &raw[9..]),
        _ => raw.to_owned(),
    }
}

fn row(body: &mut Html, label: &'static str, value: Option<&str>) {
    let Some(value) = value else { return };
    body.markup("<tr><th>")
        .markup(label)
        .markup("</th><td>")
        .text(value)
        .markup("</td></tr>");
}

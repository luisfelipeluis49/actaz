//! Authorized NFS-e XML identity verification (B1) and XML-sourced DANFSe parsing (M5) (#439, ADR 0086).

use roxmltree::{Document, Node};

use super::danfse::DanfseView;
use super::preview::NfseDocumentSummary;
use super::provider::{AuthorizedNote, NfseEnvironment};

/// Expected identity stored on `nfse_documents` at claim time to validate any recovered note (B1).
pub struct ExpectedNoteIdentity<'a> {
    pub dps_id: &'a str,
    pub issuer_cnpj: &'a str,
    pub taker_document_digits: Option<&'a str>,
    pub service_gross_cents: i64,
}

/// Verifies that an authorized note returned by the provider actually belongs to our claimed DPS,
/// issuer, taker, and gross amount before adopting it (prevents adopting another system's note, B1).
pub fn verify_authorized_note_matches_doc(
    note: &AuthorizedNote,
    expected: &ExpectedNoteIdentity<'_>,
) -> Result<(), String> {
    let doc = Document::parse(&note.xml).map_err(|_| mismatch_msg("XML autorizado inválido ou malformado"))?;
    verify_dps_id(&doc, expected.dps_id)?;
    verify_issuer_cnpj(&doc, expected.issuer_cnpj)?;
    if let Some(taker_doc) = expected.taker_document_digits {
        verify_taker_doc(&doc, taker_doc)?;
    }
    verify_service_amount(&doc, expected.service_gross_cents)?;
    Ok(())
}

fn verify_dps_id(doc: &Document<'_>, expected_dps_id: &str) -> Result<(), String> {
    let found = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "infDPS")
        .and_then(|n| n.attribute("Id"))
        .map(str::trim);
    match found {
        Some(id) if id == expected_dps_id => Ok(()),
        _ => Err(mismatch_msg(
            "o identificador DPS da nota encontrada diverge do envio do ActaZ",
        )),
    }
}

fn verify_issuer_cnpj(doc: &Document<'_>, expected_cnpj: &str) -> Result<(), String> {
    let found = child_text_under(doc, "prest", "CNPJ").or_else(|| child_text_under(doc, "emit", "CNPJ"));
    match found.as_deref().map(digits_only) {
        Some(cnpj) if cnpj == expected_cnpj => Ok(()),
        _ => Err(mismatch_msg(
            "o CNPJ do prestador na nota encontrada diverge do escritório",
        )),
    }
}

fn verify_taker_doc(doc: &Document<'_>, expected_doc: &str) -> Result<(), String> {
    let found = child_text_under(doc, "toma", "CNPJ").or_else(|| child_text_under(doc, "toma", "CPF"));
    match found.as_deref().map(digits_only) {
        Some(digits) if digits == expected_doc => Ok(()),
        _ => Err(mismatch_msg(
            "o CPF/CNPJ do tomador na nota encontrada diverge do cliente",
        )),
    }
}

fn verify_service_amount(doc: &Document<'_>, expected_cents: i64) -> Result<(), String> {
    let found = first_tag_text(doc, "vServ").and_then(|v| parse_decimal_cents(&v));
    match found {
        Some(cents) if cents == expected_cents => Ok(()),
        _ => Err(mismatch_msg(
            "o valor dos serviços na nota encontrada diverge da fatura",
        )),
    }
}

fn mismatch_msg(detail: &str) -> String {
    format!(
        "A nota encontrada na autoridade fiscal não corresponde a esta fatura ({detail}). Outro sistema pode ter utilizado a mesma série e número de DPS; confira no portal da NFS-e, peça a um administrador para encerrar esta tentativa em conflito e configure uma série exclusiva de DPS que nenhum outro sistema utilize."
    )
}

/// Builds `DanfseView` directly from the stored authorized XML so the printable note reflects the
/// exact document authorized by the tax authority even if settings or contact data changed later (M5).
pub fn parse_danfse_from_authorized_xml(
    xml: &str,
    doc_summary: &NfseDocumentSummary,
    fallback_issuer_name: &str,
    fallback_taker_name: &str,
) -> Result<DanfseView, String> {
    let xml_doc = Document::parse(xml).map_err(|_| "XML autorizado inválido para geração do DANFSe".to_owned())?;
    let gross_cents = first_tag_text(&xml_doc, "vServ")
        .and_then(|v| parse_decimal_cents(&v))
        .ok_or_else(|| "XML autorizado sem valor dos serviços (<vServ>)".to_owned())?;
    let irrf_cents = first_tag_text(&xml_doc, "vRetIRRF")
        .and_then(|v| parse_decimal_cents(&v))
        .unwrap_or(0);
    let csrf_cents = first_tag_text(&xml_doc, "vRetCSLL")
        .and_then(|v| parse_decimal_cents(&v))
        .unwrap_or(0);
    let iss_cents = extract_retained_iss_cents(&xml_doc);
    let net_cents = first_tag_text(&xml_doc, "vLiq")
        .and_then(|v| parse_decimal_cents(&v))
        .unwrap_or(gross_cents - irrf_cents - csrf_cents - iss_cents);

    Ok(assemble_xml_danfse_view(
        &xml_doc,
        doc_summary,
        fallback_issuer_name,
        fallback_taker_name,
        (gross_cents, iss_cents, irrf_cents, csrf_cents, net_cents),
    ))
}

fn extract_xml_issuer_fields(xml_doc: &Document<'_>, fallback_issuer_name: &str) -> (String, String, Option<String>) {
    let name = child_text_under(xml_doc, "emit", "xNome")
        .or_else(|| child_text_under(xml_doc, "prest", "xNome"))
        .unwrap_or_else(|| fallback_issuer_name.to_owned());
    let cnpj = child_text_under(xml_doc, "prest", "CNPJ")
        .or_else(|| child_text_under(xml_doc, "emit", "CNPJ"))
        .unwrap_or_default();
    let im = child_text_under(xml_doc, "prest", "IM").or_else(|| child_text_under(xml_doc, "emit", "IM"));
    (name, cnpj, im)
}

struct XmlMeta {
    env: NfseEnvironment,
    issued_on_br: String,
    competence_br: String,
    nfse_number: String,
    service_code: String,
    op_simp: Option<String>,
    reg_esp: String,
}

fn extract_xml_meta(xml_doc: &Document<'_>, doc_summary: &NfseDocumentSummary) -> XmlMeta {
    let (env, issued_on_br, competence_br) = extract_xml_env_and_dates(xml_doc, doc_summary);
    let nfse_number = first_tag_text(xml_doc, "nNFSe")
        .or_else(|| doc_summary.nfse_number.clone())
        .unwrap_or_else(|| "—".to_owned());
    let service_code = first_tag_text(xml_doc, "cTribNac")
        .or_else(|| first_tag_text(xml_doc, "cTribMun"))
        .unwrap_or_default();
    XmlMeta {
        env,
        issued_on_br,
        competence_br,
        nfse_number,
        service_code,
        op_simp: first_tag_text(xml_doc, "opSimpNac"),
        reg_esp: first_tag_text(xml_doc, "regEspTrib").unwrap_or_else(|| "0".to_owned()),
    }
}

fn assemble_xml_danfse_view(
    xml_doc: &Document<'_>,
    doc_summary: &NfseDocumentSummary,
    fallback_issuer_name: &str,
    fallback_taker_name: &str,
    amounts: (i64, i64, i64, i64, i64),
) -> DanfseView {
    let meta = extract_xml_meta(xml_doc, doc_summary);
    let (issuer_name, issuer_cnpj, issuer_im) = extract_xml_issuer_fields(xml_doc, fallback_issuer_name);
    DanfseView {
        environment: meta.env,
        status: doc_summary.status.clone(),
        nfse_number: meta.nfse_number,
        access_key: doc_summary.access_key.clone().unwrap_or_default(),
        dps_id: xml_dps_id(xml_doc).unwrap_or_else(|| doc_summary.dps_id.clone()),
        issued_on_br: meta.issued_on_br,
        competence_br: meta.competence_br,
        issuer_name,
        issuer_cnpj,
        issuer_im,
        municipality_ibge: first_tag_text(xml_doc, "cLocEmi").unwrap_or_default(),
        taker_name: child_text_under(xml_doc, "toma", "xNome").unwrap_or_else(|| fallback_taker_name.to_owned()),
        taker_document: format_xml_taker_doc(xml_doc),
        service_code: meta.service_code,
        service_description: first_tag_text(xml_doc, "xDescServ").unwrap_or_default(),
        gross_cents: amounts.0,
        iss_cents: amounts.1,
        irrf_cents: amounts.2,
        csrf_cents: amounts.3,
        net_cents: amounts.4,
        tax_regime_label: regime_label_from_xml(meta.op_simp.as_deref(), &meta.reg_esp),
        iss_fixo: meta.reg_esp == "6",
    }
}

fn extract_xml_env_and_dates(
    xml_doc: &Document<'_>,
    doc_summary: &NfseDocumentSummary,
) -> (NfseEnvironment, String, String) {
    let env = match first_tag_text(xml_doc, "tpAmb").as_deref() {
        Some("1") => NfseEnvironment::Producao,
        Some("2") => NfseEnvironment::Homologacao,
        _ => NfseEnvironment::from_db(&doc_summary.environment),
    };
    let issued_iso = first_tag_text(xml_doc, "dhProc")
        .or_else(|| first_tag_text(xml_doc, "dhEmi"))
        .or_else(|| doc_summary.issued_at.clone())
        .unwrap_or_default();
    let comp_iso = first_tag_text(xml_doc, "dCompet").unwrap_or_default();
    (
        env,
        format_br_date(issued_iso.get(..10).unwrap_or(&issued_iso)),
        format_competence_br(&comp_iso),
    )
}

fn extract_retained_iss_cents(doc: &Document<'_>) -> i64 {
    let retained = first_tag_text(doc, "tpRetISSQN").as_deref() == Some("2");
    if !retained {
        return 0;
    }
    first_tag_text(doc, "vISSQN")
        .and_then(|v| parse_decimal_cents(&v))
        .unwrap_or(0)
}

fn format_xml_taker_doc(doc: &Document<'_>) -> String {
    if let Some(cnpj) = child_text_under(doc, "toma", "CNPJ") {
        return crate::support::br_documents::format_cnpj(&digits_only(&cnpj));
    }
    if let Some(cpf) = child_text_under(doc, "toma", "CPF") {
        let d = digits_only(&cpf);
        if d.len() == 11 {
            return format!("{}.{}.{}-{}", &d[..3], &d[3..6], &d[6..9], &d[9..]);
        }
        return d;
    }
    "Não informado".to_owned()
}

fn regime_label_from_xml(op_simp: Option<&str>, reg_esp: &str) -> String {
    match (op_simp, reg_esp) {
        (Some("3"), _) => "Simples Nacional (ME/EPP)".to_owned(),
        (Some("1"), "6") => "Não Optante — Sociedade de Profissionais (ISS fixo)".to_owned(),
        (Some("1"), _) => "Não Optante (Lucro Presumido / Real)".to_owned(),
        _ => "Conforme XML autorizado".to_owned(),
    }
}

fn xml_dps_id(doc: &Document<'_>) -> Option<String> {
    doc.descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "infDPS")
        .and_then(|n| n.attribute("Id"))
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

fn child_text_under(doc: &Document<'_>, parent_tag: &str, child_tag: &str) -> Option<String> {
    let parent = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == parent_tag)?;
    find_child_text(parent, child_tag)
}

fn find_child_text(parent: Node<'_, '_>, tag: &str) -> Option<String> {
    parent
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == tag)
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

fn first_tag_text(doc: &Document<'_>, tag: &str) -> Option<String> {
    doc.descendants()
        .find(|n| n.is_element() && n.tag_name().name() == tag)
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

/// Parses a decimal string like `"1000.00"` or `"1000"` into exact integer cents (no floats).
pub fn parse_decimal_cents(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    let (whole_str, frac_str) = match trimmed.split_once('.') {
        Some((w, f)) => (w, f),
        None => (trimmed, "00"),
    };
    if whole_str.is_empty() || !whole_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if !frac_str.bytes().all(|b| b.is_ascii_digit()) || frac_str.len() > 2 {
        return None;
    }
    let whole: i64 = whole_str.parse().ok()?;
    let frac: i64 = match frac_str.len() {
        0 => 0,
        1 => frac_str.parse::<i64>().ok()? * 10,
        _ => frac_str.parse().ok()?,
    };
    whole.checked_mul(100)?.checked_add(frac)
}

fn digits_only(input: &str) -> String {
    input.chars().filter(char::is_ascii_digit).collect()
}

fn format_br_date(iso: &str) -> String {
    let parts: Vec<&str> = iso.split('-').collect();
    if parts.len() == 3 {
        format!("{}/{}/{}", parts[2], parts[1], parts[0])
    } else {
        iso.to_owned()
    }
}

fn format_competence_br(iso: &str) -> String {
    if iso.len() >= 7 {
        format!("{}/{}", &iso[5..7], &iso[..4])
    } else {
        iso.to_owned()
    }
}

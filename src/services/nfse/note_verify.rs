//! Authorized NFS-e XML identity verification (B1) and XML-sourced DANFSe parsing (M5) (#439, ADR 0086).

use roxmltree::{Document, Node};

pub use super::contract::ExpectedNoteIdentity;
use super::contract::{ComparedAmounts, PrintableSource};
use super::danfse::{DanfseView, NoteAmounts};
use super::provider::{AuthorizedNote, NfseEnvironment};

/// Verifies that an authorized note returned by the provider actually belongs to our claimed DPS,
/// issuer, taker, and service amount before adopting it (prevents adopting another system's note, B1).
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
    verify_service_amount(&doc, expected.signed_request_xml)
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
    let expected = normalize_tax_id(expected_cnpj);
    match found.as_deref().map(normalize_tax_id) {
        Some(cnpj) if !expected.is_empty() && cnpj == expected => Ok(()),
        _ => Err(mismatch_msg(
            "o CNPJ do prestador na nota encontrada diverge do escritório",
        )),
    }
}

fn verify_taker_doc(doc: &Document<'_>, expected_doc: &str) -> Result<(), String> {
    let found = child_text_under(doc, "toma", "CNPJ").or_else(|| child_text_under(doc, "toma", "CPF"));
    let expected = normalize_tax_id(expected_doc);
    match found.as_deref().map(normalize_tax_id) {
        Some(doc_id) if !expected.is_empty() && doc_id == expected => Ok(()),
        _ => Err(mismatch_msg(
            "o CPF/CNPJ do tomador na nota encontrada diverge do cliente",
        )),
    }
}

/// The service value is the fee without CBS and IBS, so it is compared with the request that was sent and not with the
/// invoice.
fn verify_service_amount(doc: &Document<'_>, request: Option<&str>) -> Result<(), String> {
    let service_value = |doc: &Document<'_>| first_tag_text(doc, "vServ").and_then(|v| parse_decimal_cents(&v));
    let sent = request
        .and_then(|xml| Document::parse(xml).ok())
        .and_then(|request| service_value(&request));
    match (service_value(doc), sent) {
        (Some(found), Some(sent)) if found == sent => Ok(()),
        _ => Err(mismatch_msg(
            "o valor dos serviços na nota encontrada diverge do valor enviado",
        )),
    }
}

/// CBS and IBS totals of a national note. A group that is not there adds nothing to the note.
fn consumption_taxes(doc: &Document<'_>) -> (i64, i64) {
    let total = |group: &str, tag: &str| {
        doc.descendants()
            .find(|n| n.is_element() && n.tag_name().name() == "totCIBS")
            .and_then(|totals| totals.children().find(|n| n.tag_name().name() == group))
            .and_then(|group| find_child_text(group, tag))
            .and_then(|v| parse_decimal_cents(&v))
            .unwrap_or(0)
    };
    (total("gCBS", "vCBS"), total("gIBS", "vIBSTot"))
}

/// What the client pays before withholdings: service value, CBS and IBS as the national system calculated them.
/// `vTotNF` is not used, because it is net of the withheld taxes. Another ISS always moves this total, so the ISS is not
/// compared apart.
pub(super) fn national_compared_amounts(xml: &str) -> ComparedAmounts {
    let total = Document::parse(xml).ok().and_then(|doc| {
        let service = first_tag_text(&doc, "vServ").and_then(|v| parse_decimal_cents(&v))?;
        let (cbs, ibs) = consumption_taxes(&doc);
        Some(service + cbs + ibs)
    });
    ComparedAmounts { total, iss: None }
}

fn mismatch_msg(detail: &str) -> String {
    format!(
        "A nota encontrada na autoridade fiscal não corresponde a esta fatura ({detail}). Outro sistema pode ter utilizado a mesma série e número de DPS; confira no portal da NFS-e, peça a um administrador para encerrar esta tentativa em conflito e configure uma série exclusiva de DPS que nenhum outro sistema utilize."
    )
}

/// Builds `DanfseView` directly from the stored authorized XML so the printable note reflects the
/// exact document authorized by the tax authority even if settings or contact data changed later (M5).
pub fn parse_danfse_from_authorized_xml(source: &PrintableSource<'_>) -> Result<DanfseView, String> {
    let xml_doc =
        Document::parse(source.xml).map_err(|_| "XML autorizado inválido para geração do DANFSe".to_owned())?;
    let service_cents = first_tag_text(&xml_doc, "vServ")
        .and_then(|v| parse_decimal_cents(&v))
        .ok_or_else(|| "XML autorizado sem valor dos serviços (<vServ>)".to_owned())?;
    let withheld = |tag: &str| {
        first_tag_text(&xml_doc, tag)
            .and_then(|v| parse_decimal_cents(&v))
            .unwrap_or(0)
    };
    let (cbs_cents, ibs_cents) = consumption_taxes(&xml_doc);
    let amounts = NoteAmounts {
        service_cents,
        cbs_cents,
        ibs_cents,
        iss_cents: extract_retained_iss_cents(&xml_doc),
        irrf_cents: withheld("vRetIRRF"),
        csll_cents: withheld("vRetCSLL"),
    };
    Ok(assemble_xml_danfse_view(&xml_doc, source, amounts))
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

fn extract_xml_meta(xml_doc: &Document<'_>, source: &PrintableSource<'_>) -> XmlMeta {
    let (env, issued_on_br, competence_br) = extract_xml_env_and_dates(xml_doc, source);
    let nfse_number = first_tag_text(xml_doc, "nNFSe")
        .or_else(|| source.nfse_number.map(str::to_owned))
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

fn assemble_xml_danfse_view(xml_doc: &Document<'_>, source: &PrintableSource<'_>, amounts: NoteAmounts) -> DanfseView {
    let meta = extract_xml_meta(xml_doc, source);
    let (issuer_name, issuer_cnpj, issuer_im) = extract_xml_issuer_fields(xml_doc, source.fallback_issuer_name);
    DanfseView {
        environment: meta.env,
        status: source.status.to_owned(),
        nfse_number: meta.nfse_number,
        access_key: source.access_key.unwrap_or_default().to_owned(),
        dps_id: xml_dps_id(xml_doc).unwrap_or_else(|| source.document_id.to_owned()),
        issued_on_br: meta.issued_on_br,
        competence_br: meta.competence_br,
        issuer_name,
        issuer_cnpj,
        issuer_im,
        municipality_ibge: first_tag_text(xml_doc, "cLocEmi").unwrap_or_default(),
        taker_name: child_text_under(xml_doc, "toma", "xNome").unwrap_or_else(|| source.fallback_taker_name.to_owned()),
        taker_document: format_xml_taker_doc(xml_doc),
        service_code: meta.service_code,
        service_description: first_tag_text(xml_doc, "xDescServ").unwrap_or_default(),
        amounts,
        tax_regime_label: regime_label_from_xml(meta.op_simp.as_deref(), &meta.reg_esp),
        iss_fixo: meta.reg_esp == "6",
        total_taxes: total_taxes_text(xml_doc),
        invoice_net_cents: source.invoice_net_cents,
    }
}

/// The percentages written in the note, with a comma for the decimals.
fn total_taxes_text(xml_doc: &Document<'_>) -> String {
    let percent = |tag: &str| first_tag_text(xml_doc, tag).map(|raw| format!("{}%", raw.replace('.', ",")));
    match (percent("pTotTribFed"), percent("pTotTribEst"), percent("pTotTribMun")) {
        (Some(federal), Some(state), Some(city)) => {
            format!("federais {federal}, estaduais {state}, municipais {city}.")
        }
        _ => "não informados na nota.".to_owned(),
    }
}

fn extract_xml_env_and_dates(
    xml_doc: &Document<'_>,
    source: &PrintableSource<'_>,
) -> (NfseEnvironment, String, String) {
    let env = match first_tag_text(xml_doc, "tpAmb").as_deref() {
        Some("1") => NfseEnvironment::Producao,
        Some("2") => NfseEnvironment::Homologacao,
        _ => NfseEnvironment::from_db(source.environment),
    };
    let issued_iso = issue_moment(xml_doc)
        .or_else(|| source.issued_at.map(str::to_owned))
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
        return crate::support::br_documents::format_cnpj(&normalize_tax_id(&cnpj));
    }
    if let Some(cpf) = child_text_under(doc, "toma", "CPF") {
        let d = normalize_tax_id(&cpf);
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

/// The text of `tag` directly under `parent`, of a request or of a note.
pub(super) fn tag_text_under(xml: &str, parent: &str, tag: &str) -> Option<String> {
    child_text_under(&Document::parse(xml).ok()?, parent, tag)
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

/// Extracts the calendar date (`YYYY-MM-DD`) written directly in an ISO-8601 date or timestamp
/// (e.g. `2026-06-15T23:30:00-04:00` -> `2026-06-15`), preserving the note's own timezone without
/// shifting to UTC-3. Validates calendar month and day bounds (including leap years).
pub fn extract_iso_date_prefix(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let prefix = trimmed.get(..10)?;
    if let Some(next) = trimmed.as_bytes().get(10)
        && !matches!(*next, b'T' | b't' | b' ')
    {
        return None;
    }
    let bytes = prefix.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i32 = prefix[0..4].parse().ok()?;
    let month: u32 = prefix[5..7].parse().ok()?;
    let day: u32 = prefix[8..10].parse().ok()?;
    if !(1900..=2999).contains(&year) || !(1..=12).contains(&month) || day < 1 {
        return None;
    }
    if day > days_in_month(year, month) {
        return None;
    }
    Some(prefix.to_owned())
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// When the note was issued, as written in its XML: `<dhProc>`, or `<dhEmi>` when `<dhProc>` is missing
/// or has no valid date.
fn issue_moment(doc: &Document<'_>) -> Option<String> {
    ["dhProc", "dhEmi"]
        .into_iter()
        .filter_map(|tag| first_tag_text(doc, tag))
        .find(|raw| extract_iso_date_prefix(raw).is_some())
}

pub(super) fn extract_issue_moment_from_xml(xml: &str) -> Option<String> {
    issue_moment(&Document::parse(xml).ok()?)
}

/// Extracts the fiscal issue date (`YYYY-MM-DD`) of an authorized XML.
pub fn extract_issued_on_date_from_xml(xml: &str) -> Option<String> {
    extract_issue_moment_from_xml(xml)
        .as_deref()
        .and_then(extract_iso_date_prefix)
}

/// Strips only formatting punctuation (`.`, `-`, `/`, whitespace) and uppercases ASCII alphanumerics,
/// preserving letters in alphanumeric CNPJs (F1).
fn normalize_tax_id(input: &str) -> String {
    input
        .chars()
        .filter(|c| !matches!(c, '.' | '-' | '/' | ' ' | '\t' | '\r' | '\n'))
        .map(|c| c.to_ascii_uppercase())
        .collect()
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

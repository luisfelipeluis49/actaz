//! Sistema Nacional NFS-e v1.01 XML builders (`DPS_v1.01.xsd` and `pedRegEvento_v1.01.xsd`) (#439, ADR 0086).

use std::io::{Read, Write};

use base64::Engine;
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

use super::provider::{NfseEmissionPayload, NfseEnvironment, NfseTransportError};

const NFSE_NS: &str = "http://www.sped.fazenda.gov.br/nfse";
const VER_APLIC: &str = "ActaZ-1.0";

/// Customer identification for the `<toma>` block of the DPS (only schema-required fields).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakerData {
    pub document_kind: String, // "cpf" | "cnpj"
    pub document_digits: String,
    pub name: String,
    pub email: Option<String>,
}

/// Complete deterministic input required to build a schema-valid v1.01 DPS XML document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DpsPayload {
    pub environment: NfseEnvironment,
    pub issued_at_iso: String,   // YYYY-MM-DDThh:mm:ss-03:00
    pub competence_date: String, // YYYY-MM-DD
    pub dps_series: String,
    pub dps_number: i64,
    pub dps_id: String,
    pub municipality_ibge: String,
    pub issuer_cnpj: String,
    pub municipal_registration: Option<String>,
    pub op_simp_nac: String,            // "1" | "3"
    pub reg_ap_trib_sn: Option<String>, // "1" | "2" | "3"
    pub reg_esp_trib: String,           // "0" | "6"
    pub taker: Option<TakerData>,
    pub national_service_code: String, // 6 digits, e.g. "171401"
    pub municipal_service_code: Option<String>,
    pub nbs_code: Option<String>,
    pub service_description: String,
    pub service_gross_cents: i64, // Fee gross ONLY — never reimbursable expenses
    pub iss_retained: bool,
    pub iss_rate_bps: i32,
    pub irrf_cents: i64,
    pub csrf_cents: i64,
}

impl DpsPayload {
    pub fn from_emission(src: &NfseEmissionPayload, dps_id: &str) -> Result<Self, NfseTransportError> {
        let national_service_code = src
            .national_service_code
            .clone()
            .filter(|v| v.len() == 6)
            .ok_or_else(|| NfseTransportError::Config("missing 6-digit national_service_code".to_owned()))?;
        Ok(Self {
            environment: src.environment,
            issued_at_iso: src.issued_at_iso.clone(),
            competence_date: src.competence_date.clone(),
            dps_series: src.document_series.clone(),
            dps_number: src.document_number,
            dps_id: dps_id.to_owned(),
            municipality_ibge: src.municipality_ibge.clone(),
            issuer_cnpj: src.issuer_cnpj.clone(),
            municipal_registration: src.municipal_registration.clone(),
            op_simp_nac: src.op_simp_nac.clone(),
            reg_ap_trib_sn: src.reg_ap_trib_sn.clone(),
            reg_esp_trib: src.reg_esp_trib.clone(),
            taker: src.taker.clone(),
            national_service_code,
            municipal_service_code: src.municipal_service_code.clone(),
            nbs_code: src.nbs_code.clone(),
            service_description: src.service_description.clone(),
            service_gross_cents: src.service_gross_cents,
            iss_retained: src.iss_retained,
            iss_rate_bps: src.iss_rate_bps,
            irrf_cents: src.irrf_cents,
            csrf_cents: src.csrf_cents,
        })
    }
}

/// Input required to build a v1.01 cancellation event (`e101101`) `pedRegEvento` XML.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CancelEventPayload {
    pub environment: NfseEnvironment,
    pub event_at_iso: String,
    pub issuer_cnpj: String,
    pub access_key: String,
    pub reason_code: String, // "1" | "2" | "9"
    pub reason_text: String, // 15..=255 chars
}

/// Formats the deterministic 45-character DPS identifier per `TSIdDPS` in `tiposSimples_v1.01.xsd`:
/// `"DPS" + IBGE(7) + tipoInsc("2" for CNPJ) + CNPJ(14) + serie(5) + nDPS(15)`.
pub fn build_dps_id(municipality_ibge: &str, issuer_cnpj: &str, dps_series: &str, dps_number: i64) -> String {
    let ibge = format!("{:0>7}", digits_only(municipality_ibge));
    let cnpj = format!("{:0>14}", digits_only(issuer_cnpj));
    let series = format!("{:0>5}", digits_only(dps_series));
    let number = format!("{:0>15}", dps_number.max(1));
    format!("DPS{ibge}2{cnpj}{series}{number}")
}

/// Formats the 59-character `pedRegEvento` identifier for event `e101101` (`TSIdPedRegEvt`).
pub fn build_cancel_event_id(access_key: &str) -> String {
    format!("PRE{}101101", digits_only(access_key))
}

/// Builds an unsigned, UTF-8, prefix-free v1.01 `<DPS>` XML conforming to `DPS_v1.01.xsd`.
pub fn build_dps_xml(payload: &DpsPayload) -> String {
    let mut xml = String::with_capacity(2048);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    xml.push_str(&format!("<DPS xmlns=\"{NFSE_NS}\" versao=\"1.01\">"));
    xml.push_str(&format!("<infDPS Id=\"{}\">", escape_xml(&payload.dps_id)));
    write_dps_header(&mut xml, payload);
    write_prestador(&mut xml, payload);
    if let Some(taker) = &payload.taker {
        write_tomador(&mut xml, taker);
    }
    write_servico(&mut xml, payload);
    write_valores(&mut xml, payload);
    xml.push_str("</infDPS></DPS>");
    xml
}

/// Builds an unsigned, UTF-8, prefix-free v1.01 `<pedRegEvento>` XML for event `e101101`.
pub fn build_cancel_event_xml(payload: &CancelEventPayload) -> String {
    let event_id = build_cancel_event_id(&payload.access_key);
    let mut xml = String::with_capacity(1024);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    xml.push_str(&format!("<pedRegEvento xmlns=\"{NFSE_NS}\" versao=\"1.01\">"));
    xml.push_str(&format!("<infPedReg Id=\"{event_id}\">"));
    push_tag(&mut xml, "tpAmb", payload.environment.tp_amb());
    push_tag(&mut xml, "verAplic", VER_APLIC);
    push_tag(&mut xml, "dhEvento", &payload.event_at_iso);
    push_tag(&mut xml, "CNPJAutor", &digits_only(&payload.issuer_cnpj));
    push_tag(&mut xml, "chNFSe", &digits_only(&payload.access_key));
    xml.push_str("<e101101>");
    push_tag(&mut xml, "xDesc", "Cancelamento de NFS-e");
    push_tag(&mut xml, "cMotivo", payload.reason_code.trim());
    push_tag(&mut xml, "xMotivo", payload.reason_text.trim());
    xml.push_str("</e101101></infPedReg></pedRegEvento>");
    xml
}

/// Compresses UTF-8 XML with GZip and encodes as standard Base64 (Sefin Nacional API wire format).
pub fn gzip_base64_encode(xml: &str) -> Result<String, std::io::Error> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(xml.as_bytes())?;
    let compressed = encoder.finish()?;
    Ok(base64::engine::general_purpose::STANDARD.encode(compressed))
}

/// Decodes a Base64-encoded GZip XML payload returned by Sefin Nacional (`nfseXmlGZipB64` / `eventoXmlGZipB64`).
pub fn gzip_base64_decode(encoded: &str) -> Result<String, String> {
    let compressed = base64::engine::general_purpose::STANDARD
        .decode(encoded.trim())
        .map_err(|_| "invalid base64 payload".to_owned())?;
    let mut decoder = GzDecoder::new(compressed.as_slice());
    let mut xml = String::new();
    decoder
        .read_to_string(&mut xml)
        .map_err(|_| "invalid gzip payload".to_owned())?;
    Ok(xml)
}

/// Formats integer cents as `TSDec15V2` (e.g. `125000` -> `"1250.00"`).
pub fn format_cents_decimal(cents: i64) -> String {
    let safe = cents.max(0);
    format!("{}.{:02}", safe / 100, safe % 100)
}

/// Formats basis points (e.g. `200` = 2.00%) as `TSDec1V2` (`"2.00"`).
pub fn format_bps_rate(bps: i32) -> String {
    let safe = bps.clamp(0, 999);
    format!("{}.{:02}", safe / 100, safe % 100)
}

fn write_dps_header(xml: &mut String, payload: &DpsPayload) {
    let series = format!("{:0>5}", digits_only(&payload.dps_series));
    push_tag(xml, "tpAmb", payload.environment.tp_amb());
    push_tag(xml, "dhEmi", &payload.issued_at_iso);
    push_tag(xml, "verAplic", VER_APLIC);
    push_tag(xml, "serie", &series);
    push_tag(xml, "nDPS", &payload.dps_number.max(1).to_string());
    push_tag(xml, "dCompet", &payload.competence_date);
    push_tag(xml, "tpEmit", "1");
    push_tag(xml, "cLocEmi", &digits_only(&payload.municipality_ibge));
}

fn write_prestador(xml: &mut String, payload: &DpsPayload) {
    xml.push_str("<prest>");
    push_tag(xml, "CNPJ", &digits_only(&payload.issuer_cnpj));
    if let Some(im) = payload
        .municipal_registration
        .as_deref()
        .filter(|v| !v.trim().is_empty())
    {
        push_tag(xml, "IM", im.trim());
    }
    xml.push_str("<regTrib>");
    push_tag(xml, "opSimpNac", &payload.op_simp_nac);
    if payload.op_simp_nac == "3"
        && let Some(reg_ap) = payload.reg_ap_trib_sn.as_deref().filter(|v| !v.is_empty())
    {
        push_tag(xml, "regApTribSN", reg_ap);
    }
    push_tag(xml, "regEspTrib", &payload.reg_esp_trib);
    xml.push_str("</regTrib></prest>");
}

fn write_tomador(xml: &mut String, taker: &TakerData) {
    xml.push_str("<toma>");
    if taker.document_kind == "cnpj" {
        push_tag(xml, "CNPJ", &digits_only(&taker.document_digits));
    } else {
        push_tag(xml, "CPF", &digits_only(&taker.document_digits));
    }
    let trimmed_name: String = taker.name.trim().chars().take(150).collect();
    push_tag(xml, "xNome", &trimmed_name);
    if let Some(email) = taker
        .email
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty() && v.len() <= 80)
    {
        push_tag(xml, "email", email);
    }
    xml.push_str("</toma>");
}

fn write_servico(xml: &mut String, payload: &DpsPayload) {
    xml.push_str("<serv><locPrest>");
    push_tag(xml, "cLocPrestacao", &digits_only(&payload.municipality_ibge));
    xml.push_str("</locPrest><cServ>");
    push_tag(xml, "cTribNac", &digits_only(&payload.national_service_code));
    if let Some(mun_code) = payload
        .municipal_service_code
        .as_deref()
        .filter(|v| !v.trim().is_empty())
    {
        push_tag(xml, "cTribMun", mun_code.trim());
    }
    let desc: String = payload.service_description.trim().chars().take(2000).collect();
    push_tag(xml, "xDescServ", &desc);
    if let Some(nbs) = payload.nbs_code.as_deref().filter(|v| digits_only(v).len() == 9) {
        push_tag(xml, "cNBS", &digits_only(nbs));
    }
    xml.push_str("</cServ></serv>");
}

fn write_valores(xml: &mut String, payload: &DpsPayload) {
    xml.push_str("<valores><vServPrest>");
    push_tag(xml, "vServ", &format_cents_decimal(payload.service_gross_cents));
    xml.push_str("</vServPrest><trib>");
    write_trib_mun(xml, payload);
    write_trib_fed(xml, payload);
    // TODO(legal): Lei 12.741/2012 approximate tax disclosure uses indTotTrib=0 (Decree 8.264/2014) until IBPT table config is reviewed.
    xml.push_str("<totTrib><indTotTrib>0</indTotTrib></totTrib>");
    xml.push_str("</trib></valores>");
}

fn write_trib_mun(xml: &mut String, payload: &DpsPayload) {
    let is_special_regime = payload.reg_esp_trib != "0";
    // Anexo I rules E0588 and E0604 forbid ISS retention and pAliq when regEspTrib != 0 (e.g. Sociedade de Profissionais / ISS fixo).
    let tp_ret = if payload.iss_retained && !is_special_regime {
        "2"
    } else {
        "1"
    };
    xml.push_str("<tribMun>");
    push_tag(xml, "tribISSQN", "1");
    push_tag(xml, "tpRetISSQN", tp_ret);
    if payload.op_simp_nac == "1" && !is_special_regime && payload.iss_rate_bps > 0 {
        push_tag(xml, "pAliq", &format_bps_rate(payload.iss_rate_bps));
    }
    xml.push_str("</tribMun>");
}

fn write_trib_fed(xml: &mut String, payload: &DpsPayload) {
    if payload.op_simp_nac == "3" || (payload.irrf_cents <= 0 && payload.csrf_cents <= 0) {
        return;
    }
    xml.push_str("<tribFed>");
    // TODO(legal): confirm whether per-tax rounding of combined 4.65% CSRF (0.65% PIS + 3.00% COFINS + 1.00% CSLL) requires separate stored columns.
    let (pis, cofins, csll) = split_csrf_cents(payload.csrf_cents);
    if payload.csrf_cents > 0 {
        xml.push_str("<piscofins>");
        push_tag(xml, "CST", "01");
        push_tag(xml, "vPis", &format_cents_decimal(pis));
        push_tag(xml, "vCofins", &format_cents_decimal(cofins));
        push_tag(xml, "tpRetPisCofins", "3");
        xml.push_str("</piscofins>");
    }
    if payload.irrf_cents > 0 {
        push_tag(xml, "vRetIRRF", &format_cents_decimal(payload.irrf_cents));
    }
    if csll > 0 {
        push_tag(xml, "vRetCSLL", &format_cents_decimal(csll));
    }
    xml.push_str("</tribFed>");
}

fn split_csrf_cents(csrf_cents: i64) -> (i64, i64, i64) {
    if csrf_cents <= 0 {
        return (0, 0, 0);
    }
    let pis = (csrf_cents * 65 + 232) / 465;
    let csll = (csrf_cents * 100 + 232) / 465;
    let cofins = (csrf_cents - pis - csll).max(0);
    (pis, cofins, csll)
}

fn push_tag(xml: &mut String, name: &str, value: &str) {
    xml.push('<');
    xml.push_str(name);
    xml.push('>');
    xml.push_str(&escape_xml(value));
    xml.push_str("</");
    xml.push_str(name);
    xml.push('>');
}

fn digits_only(input: &str) -> String {
    input.chars().filter(char::is_ascii_digit).collect()
}

pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

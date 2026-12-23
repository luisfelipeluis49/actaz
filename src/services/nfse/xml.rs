//! Sistema Nacional NFS-e v1.01 XML builders (`DPS_v1.01.xsd` and `pedRegEvento_v1.01.xsd`) (#439, ADR 0086).
//!
//! Follows official Nota Técnica SE/CGNFS-e nº 007 v1.0 (2026-02-07) for PIS/COFINS/CSLL:
//! withheld social contributions (CSRF = PIS + COFINS + CSLL) are summed in `<vRetCSLL>` with
//! `<piscofins><CST>00</CST><tpRetPisCofins>3</tpRetPisCofins></piscofins>`, never placed in
//! `<vPis>`/`<vCofins>` (which are strictly own-tax debits).

use std::io::{Read, Write};

use base64::Engine;
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

use super::client_details::{ClientAddress, ClientDetails};
use super::provider::{NfseEmissionPayload, NfseEnvironment, NfseTransportError};

const NFSE_NS: &str = "http://www.sped.fazenda.gov.br/nfse";
const VER_APLIC: &str = "ActaZ-1.0";

/// Maximum base64-encoded payload accepted from a provider (2 MiB).
pub const MAX_BASE64_PAYLOAD_BYTES: usize = 2 * 1024 * 1024;
/// Maximum uncompressed XML payload accepted after gunzip (4 MiB) to stop gzip bombs.
pub const MAX_UNPACKED_XML_BYTES: usize = 4 * 1024 * 1024;

/// Customer identification for the `<toma>` block of the DPS (only schema-required fields).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakerData {
    pub document_kind: String, // "cpf" | "cnpj"
    pub document_digits: String,
    pub name: String,
    pub email: Option<String>,
    /// Only city layouts send the address and the personal-use answer.
    pub address: Option<ClientAddress>,
    pub personal_use: Option<bool>,
}

impl TakerData {
    pub(super) fn details(&self) -> ClientDetails {
        ClientDetails {
            address: self.address.clone(),
            personal_use: self.personal_use,
        }
    }
}

/// Firm-configured IBS/CBS classification (no default; validated against Anexo I / NT 007 / NT 009).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IbsCbsClassification {
    pub c_ind_op: String,     // 6 digits (Anexo VII / LC 214/2025 Art. 11)
    pub cst: String,          // 3 digits
    pub c_class_trib: String, // 6 digits starting with cst (E0959)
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
    pub ibscbs: Option<IbsCbsClassification>,
    pub public_body_payer: bool,
    pub service_description: String,
    pub service_gross_cents: i64, // Fee gross ONLY — never reimbursable expenses
    pub iss_retained: bool,
    pub iss_rate_bps: Option<i32>,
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
        if let Some(bps) = src.iss_rate_bps
            && !(0..=999).contains(&bps)
        {
            return Err(NfseTransportError::Config(
                "ISS rate exceeds TSDec1V2 maximum (9.99%)".to_owned(),
            ));
        }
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
            ibscbs: src.ibscbs.clone(),
            public_body_payer: src.public_body_payer,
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

/// Returns `true` when `raw` (ignoring `.`/`-`/`/`/space) is a 14-digit numeric CNPJ accepted by
/// `tiposSimples_v1.01.xsd` (`TSCNPJ`: `[0-9]{14}`). Alphanumeric CNPJs return `false` (F1).
pub fn is_numeric_cnpj(raw: &str) -> bool {
    let cleaned = strip_tax_id_separators(raw);
    cleaned.len() == 14 && cleaned.bytes().all(|b| b.is_ascii_digit())
}

fn strip_tax_id_separators(raw: &str) -> String {
    raw.chars()
        .filter(|c| !matches!(c, '.' | '-' | '/' | ' ' | '\t' | '\r' | '\n'))
        .collect()
}

fn require_numeric_cnpj(raw: &str, role: &str) -> Result<String, NfseTransportError> {
    let cleaned = strip_tax_id_separators(raw);
    if cleaned.len() != 14 || !cleaned.bytes().all(|b| b.is_ascii_digit()) {
        return Err(NfseTransportError::Config(format!(
            "{role} CNPJ must be 14 numeric digits under tiposSimples_v1.01.xsd (TSCNPJ)"
        )));
    }
    Ok(cleaned)
}

fn require_numeric_cpf(raw: &str) -> Result<String, NfseTransportError> {
    let cleaned = strip_tax_id_separators(raw);
    if cleaned.len() != 11 || !cleaned.bytes().all(|b| b.is_ascii_digit()) {
        return Err(NfseTransportError::Config(
            "taker CPF must be 11 numeric digits under tiposSimples_v1.01.xsd (TSCPF)".to_owned(),
        ));
    }
    Ok(cleaned)
}

/// Formats the deterministic 45-character DPS identifier per `TSIdDPS` in `tiposSimples_v1.01.xsd`:
/// `"DPS" + IBGE(7) + tipoInsc("2" for CNPJ) + CNPJ(14) + serie(5) + nDPS(15)`.
/// Refuses non-numeric (e.g. alphanumeric) CNPJs instead of stripping letters (F1).
pub fn build_dps_id(
    municipality_ibge: &str,
    issuer_cnpj: &str,
    dps_series: &str,
    dps_number: i64,
) -> Result<String, NfseTransportError> {
    let ibge = digits_only(municipality_ibge);
    if ibge.len() != 7 {
        return Err(NfseTransportError::Config(
            "municipality IBGE code must be 7 numeric digits".to_owned(),
        ));
    }
    let cnpj = require_numeric_cnpj(issuer_cnpj, "issuer")?;
    let series = format!("{:0>5}", digits_only(dps_series));
    let number = format!("{:0>15}", dps_number.max(1));
    Ok(format!("DPS{ibge}2{cnpj}{series}{number}"))
}

/// Formats the 59-character `pedRegEvento` identifier for event `e101101` (`TSIdPedRegEvt`).
pub fn build_cancel_event_id(access_key: &str) -> String {
    format!("PRE{}101101", digits_only(access_key))
}

/// Builds an unsigned, UTF-8, prefix-free v1.01 `<DPS>` XML conforming to `DPS_v1.01.xsd`.
pub fn build_dps_xml(payload: &DpsPayload) -> Result<String, NfseTransportError> {
    if let Some(bps) = payload.iss_rate_bps
        && !(0..=999).contains(&bps)
    {
        return Err(NfseTransportError::Config(
            "ISS rate outside layout TSDec1V2 range (0.00%..=9.99%)".to_owned(),
        ));
    }
    let mut xml = String::with_capacity(2048);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    xml.push_str(&format!("<DPS xmlns=\"{NFSE_NS}\" versao=\"1.01\">"));
    xml.push_str(&format!("<infDPS Id=\"{}\">", escape_xml(&payload.dps_id)));
    write_dps_header(&mut xml, payload);
    write_prestador(&mut xml, payload)?;
    if let Some(taker) = &payload.taker {
        write_tomador(&mut xml, taker)?;
    }
    write_servico(&mut xml, payload);
    write_valores(&mut xml, payload)?;
    if let Some(ibscbs) = &payload.ibscbs {
        write_ibscbs(&mut xml, ibscbs)?;
    }
    xml.push_str("</infDPS></DPS>");
    Ok(xml)
}

/// Builds an unsigned, UTF-8, prefix-free v1.01 `<pedRegEvento>` XML for event `e101101`.
pub fn build_cancel_event_xml(payload: &CancelEventPayload) -> Result<String, NfseTransportError> {
    let cnpj = require_numeric_cnpj(&payload.issuer_cnpj, "issuer")?;
    let event_id = build_cancel_event_id(&payload.access_key);
    let mut xml = String::with_capacity(1024);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    xml.push_str(&format!("<pedRegEvento xmlns=\"{NFSE_NS}\" versao=\"1.01\">"));
    xml.push_str(&format!("<infPedReg Id=\"{event_id}\">"));
    push_tag(&mut xml, "tpAmb", payload.environment.tp_amb());
    push_tag(&mut xml, "verAplic", VER_APLIC);
    push_tag(&mut xml, "dhEvento", &payload.event_at_iso);
    push_tag(&mut xml, "CNPJAutor", &cnpj);
    push_tag(&mut xml, "chNFSe", &digits_only(&payload.access_key));
    xml.push_str("<e101101>");
    push_tag(&mut xml, "xDesc", "Cancelamento de NFS-e");
    push_tag(&mut xml, "cMotivo", payload.reason_code.trim());
    push_tag(&mut xml, "xMotivo", payload.reason_text.trim());
    xml.push_str("</e101101></infPedReg></pedRegEvento>");
    Ok(xml)
}

/// Compresses UTF-8 XML with GZip and encodes as standard Base64 (Sefin Nacional API wire format).
pub fn gzip_base64_encode(xml: &str) -> Result<String, std::io::Error> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(xml.as_bytes())?;
    let compressed = encoder.finish()?;
    Ok(base64::engine::general_purpose::STANDARD.encode(compressed))
}

/// Decodes a Base64-encoded GZip XML payload with strict input and decompressed size caps (L1).
pub fn gzip_base64_decode(encoded: &str) -> Result<String, String> {
    let trimmed = encoded.trim();
    if trimmed.len() > MAX_BASE64_PAYLOAD_BYTES {
        return Err("encoded XML payload exceeds size limit".to_owned());
    }
    let compressed = base64::engine::general_purpose::STANDARD
        .decode(trimmed)
        .map_err(|_| "invalid base64 payload".to_owned())?;
    let decoder = GzDecoder::new(compressed.as_slice());
    let mut buf = Vec::new();
    decoder
        .take((MAX_UNPACKED_XML_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|_| "invalid gzip payload".to_owned())?;
    if buf.len() > MAX_UNPACKED_XML_BYTES {
        return Err("decompressed XML payload exceeds size limit".to_owned());
    }
    String::from_utf8(buf).map_err(|_| "XML payload is not valid UTF-8".to_owned())
}

/// Formats integer cents as `TSDec15V2` (e.g. `125000` -> `"1250.00"`).
pub fn format_cents_decimal(cents: i64) -> String {
    let safe = cents.max(0);
    format!("{}.{:02}", safe / 100, safe % 100)
}

/// Formats basis points (e.g. `200` = 2.00%) as `TSDec1V2` (`"2.00"`). Refuses values outside `0..=999` (L2).
pub fn format_bps_rate(bps: i32) -> Result<String, NfseTransportError> {
    if !(0..=999).contains(&bps) {
        return Err(NfseTransportError::Config(
            "ISS rate outside layout TSDec1V2 range (0.00%..=9.99%)".to_owned(),
        ));
    }
    Ok(format!("{}.{:02}", bps / 100, bps % 100))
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

fn write_prestador(xml: &mut String, payload: &DpsPayload) -> Result<(), NfseTransportError> {
    let cnpj = require_numeric_cnpj(&payload.issuer_cnpj, "issuer")?;
    xml.push_str("<prest>");
    push_tag(xml, "CNPJ", &cnpj);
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
    Ok(())
}

fn write_tomador(xml: &mut String, taker: &TakerData) -> Result<(), NfseTransportError> {
    xml.push_str("<toma>");
    if taker.document_kind == "cnpj" {
        let cnpj = require_numeric_cnpj(&taker.document_digits, "taker")?;
        push_tag(xml, "CNPJ", &cnpj);
    } else {
        let cpf = require_numeric_cpf(&taker.document_digits)?;
        push_tag(xml, "CPF", &cpf);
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
    Ok(())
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

fn write_valores(xml: &mut String, payload: &DpsPayload) -> Result<(), NfseTransportError> {
    xml.push_str("<valores><vServPrest>");
    push_tag(xml, "vServ", &format_cents_decimal(payload.service_gross_cents));
    xml.push_str("</vServPrest><trib>");
    write_trib_mun(xml, payload)?;
    write_trib_fed(xml, payload);
    // Anexo I v1.01 (`LEIAUTE DPS_NFS-e` R325, `RN DPS_NFS-e` R538-R542): `<totTrib>` is mandatory
    // (`1-1`), and E0712/E0713 strictly forbid `<indTotTrib>0</indTotTrib>` for BOTH ME/EPP and Não
    // Optante (permitted only for MEI). `<pTotTrib>` 0.00% satisfies E0706-E0708 (`>= 0` and `<= 100%`)
    // until IBPT percentages are parameterized (`TODO(legal)`).
    xml.push_str("<totTrib><pTotTrib><pTotTribFed>0.00</pTotTribFed><pTotTribEst>0.00</pTotTribEst><pTotTribMun>0.00</pTotTribMun></pTotTrib></totTrib>");
    xml.push_str("</trib></valores>");
    Ok(())
}

fn write_trib_mun(xml: &mut String, payload: &DpsPayload) -> Result<(), NfseTransportError> {
    let is_special_regime = payload.reg_esp_trib != "0";
    // Anexo I rules E0588 and E0604 forbid ISS retention and pAliq when regEspTrib != 0 (Sociedade de Profissionais / ISS fixo).
    let tp_ret = if payload.iss_retained && !is_special_regime {
        "2"
    } else {
        "1"
    };
    xml.push_str("<tribMun>");
    push_tag(xml, "tribISSQN", "1");
    push_tag(xml, "tpRetISSQN", tp_ret);
    if payload.op_simp_nac == "1"
        && !is_special_regime
        && let Some(bps) = payload.iss_rate_bps
        && bps > 0
    {
        let rate = format_bps_rate(bps)?;
        push_tag(xml, "pAliq", &rate);
    }
    xml.push_str("</tribMun>");
    Ok(())
}

/// Official NT SE/CGNFS-e nº 007 v1.0 (2026-02-07, §2.c, pp. 4–6) & Anexo I v1.01:
/// - `tribFed` (R313), `piscofins` (R314), and own-tax `vBCPisCofins`/`pAliqPis`/`pAliqCofins`/`vPis`/`vCofins`
///   (R316–R320) are all explicitly optional (`0-1`), and every Anexo I validation rule (`E0677`, `E0686`,
///   `E0692`, `E0694`, `E0696`) is conditional ("Se ... for informado");
/// - `<vPis>` and `<vCofins>` are strictly for OWN-tax debits (`apuração própria`) and MUST NOT hold withheld taxes;
/// - withheld PIS/COFINS/CSLL (CSRF 4.65%) MUST be summed in `<vRetCSLL>` paired with `<tpRetPisCofins>3</tpRetPisCofins>` (E0720/E0724).
/// - TODO(legal): confirm whether RFB practice expects Lucro Presumido/Real firms to opt in to declaring own PIS/COFINS even though Anexo I v1.01 makes them optional (`0-1`).
fn write_trib_fed(xml: &mut String, payload: &DpsPayload) {
    if payload.op_simp_nac == "3" || (payload.irrf_cents <= 0 && payload.csrf_cents <= 0) {
        return;
    }
    xml.push_str("<tribFed>");
    if payload.csrf_cents > 0 {
        xml.push_str("<piscofins>");
        push_tag(xml, "CST", "00");
        push_tag(xml, "tpRetPisCofins", "3");
        xml.push_str("</piscofins>");
    }
    if payload.irrf_cents > 0 {
        push_tag(xml, "vRetIRRF", &format_cents_decimal(payload.irrf_cents));
    }
    if payload.csrf_cents > 0 {
        push_tag(xml, "vRetCSLL", &format_cents_decimal(payload.csrf_cents));
    }
    xml.push_str("</tribFed>");
}

fn write_ibscbs(xml: &mut String, ibscbs: &IbsCbsClassification) -> Result<(), NfseTransportError> {
    let c_ind_op = digits_only(&ibscbs.c_ind_op);
    let cst = digits_only(&ibscbs.cst);
    let c_class_trib = digits_only(&ibscbs.c_class_trib);
    if c_ind_op.len() != 6 || cst.len() != 3 || c_class_trib.len() != 6 || !c_class_trib.starts_with(&cst) {
        return Err(NfseTransportError::Config(
            "invalid IBS/CBS classification (cIndOp/CST/cClassTrib)".to_owned(),
        ));
    }
    xml.push_str("<IBSCBS>");
    push_tag(xml, "finNFSe", "0");
    push_tag(xml, "cIndOp", &c_ind_op);
    push_tag(xml, "indDest", "0");
    xml.push_str("<valores><trib><gIBSCBS>");
    push_tag(xml, "CST", &cst);
    push_tag(xml, "cClassTrib", &c_class_trib);
    xml.push_str("</gIBSCBS></trib></valores></IBSCBS>");
    Ok(())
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

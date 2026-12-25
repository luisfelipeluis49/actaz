//! Sistema Nacional NFS-e v1.02 documents (`DPS_v1.02.xsd` and `pedRegEvento_v1.02.xsd`) and their identifiers
//! (#439, #459, ADR 0086). `xml_dps` writes the groups of the DPS.

use crate::services::invoicing::PayerAnswers;

use super::client_details::{ClientAddress, ClientDetails};
use super::national_fields::{ApproximateTaxes, PublicSale};
use super::provider::{NfseEmissionPayload, NfseEnvironment, NfseTransportError};
use super::xml_dps::{write_dps_header, write_ibscbs, write_prestador, write_servico, write_tomador, write_valores};
pub use super::xml_text::{
    MAX_BASE64_PAYLOAD_BYTES, MAX_UNPACKED_XML_BYTES, escape_xml, format_cents_decimal, gzip_base64_decode,
    gzip_base64_encode,
};
use super::xml_text::{digits_only, push_tag};

const NFSE_NS: &str = "http://www.sped.fazenda.gov.br/nfse";
/// Version of the national layout ActaZ sends and reads.
const LAYOUT_VERSION: &str = "1.02";
pub(super) const VER_APLIC: &str = "ActaZ-1.0";

/// Customer identification for the `<toma>` block of the DPS (only schema-required fields).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakerData {
    pub document_kind: String, // "cpf" | "cnpj"
    pub document_digits: String,
    pub name: String,
    pub email: Option<String>,
    pub address: Option<ClientAddress>,
    pub personal_use: Option<bool>,
    /// See `ClientDetails::public_body_level`.
    pub public_body_level: Option<String>,
    pub federal_state_company: Option<bool>,
    pub csll_agreement: Option<bool>,
}

impl TakerData {
    pub(super) fn details(&self) -> ClientDetails {
        ClientDetails {
            address: self.address.clone(),
            personal_use: self.personal_use,
            public_body_level: self.public_body_level.clone(),
            federal_state_company: self.federal_state_company,
            csll_agreement: self.csll_agreement,
        }
    }

    /// The answers that decide the withheld IRRF and CSLL. They are about a company number only.
    pub(super) fn payer_answers(&self) -> PayerAnswers<'_> {
        if !self.is_company() {
            return PayerAnswers::default();
        }
        PayerAnswers {
            public_body_level: self.public_body_level.as_deref(),
            federal_state_company: self.federal_state_company,
            csll_agreement: self.csll_agreement,
        }
    }

    pub(super) fn is_company(&self) -> bool {
        self.document_kind == "cnpj"
    }

    /// Government of a public-law body (`1` to `4`). Only a company number can belong to one.
    pub(super) fn public_level(&self) -> Option<&str> {
        self.public_body_level
            .as_deref()
            .filter(|level| self.is_company() && *level != "0")
    }
}

/// Firm-configured IBS/CBS classification (no default; validated against Anexo I / NT 007 / NT 009).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IbsCbsClassification {
    pub c_ind_op: String,     // 6 digits (Anexo VII / LC 214/2025 Art. 11)
    pub cst: String,          // 3 digits
    pub c_class_trib: String, // 6 digits starting with cst (E0959)
}

/// Complete deterministic input required to build a schema-valid v1.02 DPS XML document. The issuer is a firm outside
/// Simples: the layout for the others is not published yet.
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
    pub reg_esp_trib: String, // "0" | "6"
    pub taker: Option<TakerData>,
    pub national_service_code: String, // 6 digits, e.g. "171401"
    pub municipal_service_code: Option<String>,
    pub nbs_code: Option<String>,
    pub ibscbs: IbsCbsClassification,
    pub service_description: String,
    /// `vServ`: the agreed fee without CBS and IBS (`fee_split`), and never reimbursable expenses.
    pub service_cents: i64,
    pub iss_retained: bool,
    pub irrf_cents: i64,
    pub csll_cents: i64,
    pub approximate: ApproximateTaxes,
    pub public_sale: Option<PublicSale>,
    pub taker_address: Option<ClientAddress>,
}

impl DpsPayload {
    pub fn from_emission(src: &NfseEmissionPayload, dps_id: &str) -> Result<Self, NfseTransportError> {
        let missing = |what: &str| NfseTransportError::Config(format!("missing {what}"));
        let national_service_code = src
            .national_service_code
            .clone()
            .filter(|v| v.len() == 6)
            .ok_or_else(|| missing("6-digit national_service_code"))?;
        if src.op_simp_nac != "1" {
            return Err(missing("published layout for this tax regime"));
        }
        let national = src.national.clone();
        let split = national.split.ok_or_else(|| missing("split of the fee"))?;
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
            reg_esp_trib: src.reg_esp_trib.clone(),
            taker: src.taker.clone(),
            national_service_code,
            municipal_service_code: src.municipal_service_code.clone(),
            nbs_code: src.nbs_code.clone(),
            ibscbs: src.ibscbs.clone().ok_or_else(|| missing("IBS/CBS classification"))?,
            service_description: src.service_description.clone(),
            service_cents: split.service_cents,
            iss_retained: src.iss_retained,
            irrf_cents: src.irrf_cents,
            csll_cents: src.csll_cents,
            approximate: national
                .approximate
                .ok_or_else(|| missing("approximate total taxes (Lei 12.741/2012)"))?,
            public_sale: national.public_sale,
            taker_address: national.taker_address,
        })
    }
}

/// Input required to build a v1.02 cancellation event (`e101101`) `pedRegEvento` XML.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CancelEventPayload {
    pub environment: NfseEnvironment,
    pub event_at_iso: String,
    pub issuer_cnpj: String,
    pub access_key: String,
    pub reason_code: String, // "1" | "2" | "9"
    pub reason_text: String, // 15..=255 chars
}

fn strip_tax_id_separators(raw: &str) -> String {
    raw.chars()
        .filter(|c| !matches!(c, '.' | '-' | '/' | ' ' | '\t' | '\r' | '\n'))
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// `TSCNPJ` of `tiposSimples_v1.02.xsd`: 14 digits or capital letters.
pub(super) fn require_cnpj(raw: &str, role: &str) -> Result<String, NfseTransportError> {
    let cleaned = strip_tax_id_separators(raw);
    if cleaned.len() != 14 || !cleaned.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase()) {
        return Err(NfseTransportError::Config(format!(
            "{role} CNPJ must have 14 digits or letters (TSCNPJ)"
        )));
    }
    Ok(cleaned)
}

pub(super) fn require_cpf(raw: &str) -> Result<String, NfseTransportError> {
    let cleaned = strip_tax_id_separators(raw);
    if cleaned.len() != 11 || !cleaned.bytes().all(|b| b.is_ascii_digit()) {
        return Err(NfseTransportError::Config(
            "taker CPF must have 11 digits (TSCPF)".to_owned(),
        ));
    }
    Ok(cleaned)
}

/// `TSChaveNFSe` of `tiposSimples_v1.02.xsd`: the CNPJ and the random part may have capital letters
/// (NT 009, items 2.1 and 2.17).
pub fn is_access_key(key: &str) -> bool {
    let bytes = key.as_bytes();
    let digits = |range: std::ops::Range<usize>| bytes[range].iter().all(u8::is_ascii_digit);
    bytes.len() == 50
        && bytes.iter().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
        && digits(0..9)
        && digits(23..45)
        && digits(49..50)
}

/// The key without spaces or punctuation, in capital letters.
pub(super) fn clean_access_key(raw: &str) -> String {
    raw.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// Formats the deterministic 45-character DPS identifier per `TSIdDPS` in `tiposSimples_v1.02.xsd`:
/// `"DPS" + IBGE(7) + tipoInsc("2" for CNPJ) + CNPJ(14) + serie(5) + nDPS(15)`.
/// The letters of an alphanumeric CNPJ are kept (F1).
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
    let cnpj = require_cnpj(issuer_cnpj, "issuer")?;
    let series = format!("{:0>5}", digits_only(dps_series));
    let number = format!("{:0>15}", dps_number.max(1));
    Ok(format!("DPS{ibge}2{cnpj}{series}{number}"))
}

/// Formats the 59-character `pedRegEvento` identifier for event `e101101` (`TSIdPedRegEvt`).
pub fn build_cancel_event_id(access_key: &str) -> String {
    format!("PRE{}101101", clean_access_key(access_key))
}

/// Builds an unsigned, UTF-8, prefix-free v1.02 `<DPS>` XML conforming to `DPS_v1.02.xsd`.
pub fn build_dps_xml(payload: &DpsPayload) -> Result<String, NfseTransportError> {
    let mut xml = String::with_capacity(2048);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    xml.push_str(&format!("<DPS xmlns=\"{NFSE_NS}\" versao=\"{LAYOUT_VERSION}\">"));
    xml.push_str(&format!("<infDPS Id=\"{}\">", escape_xml(&payload.dps_id)));
    write_dps_header(&mut xml, payload);
    write_prestador(&mut xml, payload)?;
    if let Some(taker) = &payload.taker {
        write_tomador(&mut xml, taker, payload.taker_address.as_ref())?;
    }
    // The client is also who receives the service.
    push_tag(&mut xml, "indDest", "0");
    write_servico(&mut xml, payload);
    write_valores(&mut xml, payload);
    write_ibscbs(&mut xml, &payload.ibscbs, payload.public_sale.as_ref())?;
    xml.push_str("</infDPS></DPS>");
    Ok(xml)
}

/// Builds an unsigned, UTF-8, prefix-free v1.02 `<pedRegEvento>` XML for event `e101101`.
pub fn build_cancel_event_xml(payload: &CancelEventPayload) -> Result<String, NfseTransportError> {
    let cnpj = require_cnpj(&payload.issuer_cnpj, "issuer")?;
    let event_id = build_cancel_event_id(&payload.access_key);
    let mut xml = String::with_capacity(1024);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    xml.push_str(&format!(
        "<pedRegEvento xmlns=\"{NFSE_NS}\" versao=\"{LAYOUT_VERSION}\">"
    ));
    xml.push_str(&format!("<infPedReg Id=\"{event_id}\">"));
    push_tag(&mut xml, "tpAmb", payload.environment.tp_amb());
    push_tag(&mut xml, "verAplic", VER_APLIC);
    push_tag(&mut xml, "dhEvento", &payload.event_at_iso);
    push_tag(&mut xml, "CNPJAutor", &cnpj);
    push_tag(&mut xml, "chNFSe", &clean_access_key(&payload.access_key));
    xml.push_str("<e101101>");
    push_tag(&mut xml, "xDesc", "Cancelamento de NFS-e");
    push_tag(&mut xml, "cMotivo", payload.reason_code.trim());
    push_tag(&mut xml, "xMotivo", payload.reason_text.trim());
    xml.push_str("</e101101></infPedReg></pedRegEvento>");
    Ok(xml)
}

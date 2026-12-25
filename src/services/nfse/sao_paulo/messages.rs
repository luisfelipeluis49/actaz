//! Request messages of the city's layout v2 (`PedidoEnvioLoteRPS_v02`, `PedidoConsultaNFe_v02`,
//! `PedidoCancelamentoNFe_v02`), signed and without spaces between tags (manual v3.4.2, p. 16).

use laravel::time::ToSpan;
use laravel::time::civil::Date;

use crate::services::certificates::{LoadedA1Certificate, sign_xml_enveloped};
use crate::services::nfse::fixed_iss::FixedIssForm;
use crate::services::nfse::national_fields::PublicSale;
use crate::services::nfse::provider::{NfseEmissionPayload, NfseTransportError};
use crate::services::nfse::xml::{TakerData, escape_xml, format_cents_decimal};

use super::address::CityAddress;
use super::rps_key::RpsKey;
use super::sha1_signer::{RsaSha1, sign_text};
use super::signature_text::{RpsSignatureFields, TakerKind, cancellation_signature_text, rps_signature_text};
use super::text::{to_city_multiline, to_city_text};

const ROOT_NAMESPACES: &str = "xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns=\"http://www.prefeitura.sp.gov.br/nfe\"";
pub(super) const MAX_NAME_CHARS: usize = 75;
pub(super) const MAX_EMAIL_CHARS: usize = 75;
pub(super) const MAX_DESCRIPTION_CHARS: usize = 2000;
/// Largest message the city accepts (p. 18).
const MAX_MESSAGE_BYTES: usize = 500 * 1024;
/// The only taxation ActaZ issues: taxed in the city of São Paulo.
pub(super) const TAXED_IN_CITY: &str = "T";

/// Everything São Paulo needs that the shared payload keeps optional, already checked.
struct RpsValues<'a> {
    key: RpsKey,
    issue_date: &'a str,
    taker: &'a TakerData,
    personal_use: bool,
    service_code: &'a str,
    nbs: &'a str,
    c_ind_op: &'a str,
    c_class_trib: &'a str,
    iss_rate_bps: i32,
    withheld_csll_cents: i64,
    public_sale: Option<&'a PublicSale>,
}

fn missing(what: &str) -> NfseTransportError {
    NfseTransportError::Config(format!("São Paulo RPS without {what}"))
}

impl<'a> RpsValues<'a> {
    fn from_payload(key: &RpsKey, src: &'a NfseEmissionPayload) -> Result<Self, NfseTransportError> {
        let issue_date = service_day(src)?;
        // The split exists only from the start of the new rules, with the rates of the year and a usable reduction.
        let split = src.national.split.ok_or_else(|| missing("split of the fee"))?;
        if src.municipal_tax.rps_taxation.as_deref() != Some(TAXED_IN_CITY) {
            return Err(missing("supported taxation"));
        }
        let ibscbs = src.ibscbs.as_ref().ok_or_else(|| missing("IBS/CBS classification"))?;
        let taker = src.taker.as_ref().ok_or_else(|| missing("client document"))?;
        Ok(Self {
            key: key.clone(),
            issue_date,
            taker,
            personal_use: taker.personal_use.ok_or_else(|| missing("personal use answer"))?,
            service_code: src
                .municipal_service_code
                .as_deref()
                .ok_or_else(|| missing("service code"))?,
            nbs: src.nbs_code.as_deref().ok_or_else(|| missing("NBS"))?,
            c_ind_op: &ibscbs.c_ind_op,
            c_class_trib: &ibscbs.c_class_trib,
            iss_rate_bps: iss_rate(src, split.iss_rate_bps)?,
            withheld_csll_cents: withheld_csll(src)?,
            public_sale: public_sale(src, taker)?,
        })
    }
}

/// An amount that joins PIS, COFINS and CSLL is from before the new rules.
fn withheld_csll(src: &NfseEmissionPayload) -> Result<i64, NfseTransportError> {
    match src.csrf_cents {
        0 => Ok(src.csll_cents),
        _ => Err(missing("CSLL apart from PIS and COFINS")),
    }
}

/// An unknown answer, or a purchase without its kind, never goes out as a sale to a private company.
fn public_sale<'a>(
    src: &'a NfseEmissionPayload,
    taker: &TakerData,
) -> Result<Option<&'a PublicSale>, NfseTransportError> {
    if taker.is_company() && taker.public_body_level.is_none() {
        return Err(missing("public body answer"));
    }
    let sale = src.national.public_sale.as_ref();
    if sale.map(|sale| sale.level.as_str()) != taker.public_level() {
        return Err(missing("kind of government purchase"));
    }
    Ok(sale)
}

/// The date of the RPS. The city takes it as the date of the taxable event, so one outside the invoice's competence
/// month would tax the service in the wrong month, and it refuses a future one (313).
fn service_day(src: &NfseEmissionPayload) -> Result<&str, NfseTransportError> {
    let day = src
        .service_date
        .as_deref()
        .ok_or_else(|| missing("day of the service"))?;
    let today = src.issued_at_iso.get(..10).ok_or_else(|| missing("issue date"))?;
    if day.len() != 10 || day.get(..7) != src.competence_date.get(..7) || day > today {
        return Err(NfseTransportError::Config(
            "RPS date outside the month of the service or in the future".to_owned(),
        ));
    }
    Ok(day)
}

/// The rate of the split. Without one the firm has a fixed ISS, and the rate follows the form learned from the city.
fn iss_rate(src: &NfseEmissionPayload, of_split: Option<i32>) -> Result<i32, NfseTransportError> {
    let fixed = src.municipal_tax.fixed_iss_form.filter(|_| !src.iss_retained);
    of_split
        .or(fixed.map(FixedIssForm::rate_bps))
        .ok_or_else(|| missing("ISS rate"))
}

/// Builds and signs the lot with one RPS, all or nothing (`transacao=true`, p. 59).
pub(super) fn build_signed_lot(
    payload: &NfseEmissionPayload,
    key: &RpsKey,
    cert: &LoadedA1Certificate,
) -> Result<String, NfseTransportError> {
    let values = RpsValues::from_payload(key, payload)?;
    let mut xml = open_root("PedidoEnvioLoteRPS", &payload.issuer_cnpj);
    push_tag(&mut xml, "transacao", "true");
    push_tag(&mut xml, "dtInicio", &day_before(values.issue_date)?);
    push_tag(&mut xml, "dtFim", values.issue_date);
    push_tag(&mut xml, "QtdRPS", "1");
    xml.push_str("</Cabecalho><RPS xmlns=\"\">");
    write_rps_identity(&mut xml, payload, &values, cert)?;
    write_rps_amounts(&mut xml, payload, &values);
    write_taker(&mut xml, values.taker)?;
    write_service(&mut xml, payload, &values);
    xml.push_str("</RPS></PedidoEnvioLoteRPS>");
    sign_message(cert, &xml)
}

/// The lot's end date must be later than its start (refusal 108) and not after today (107).
fn day_before(iso_date: &str) -> Result<String, NfseTransportError> {
    iso_date
        .parse::<Date>()
        .ok()
        .and_then(|date| date.checked_sub(1.day()).ok())
        .map(|date| date.to_string())
        .ok_or_else(|| missing("valid issue date"))
}

fn write_rps_identity(
    xml: &mut String,
    payload: &NfseEmissionPayload,
    values: &RpsValues<'_>,
    cert: &LoadedA1Certificate,
) -> Result<(), NfseTransportError> {
    let signed_text = rps_signature_text(&RpsSignatureFields {
        registration: values.key.registration(),
        series: values.key.series(),
        number: values.key.number(),
        issue_date: values.issue_date,
        taxation: 'T',
        iss_retained: payload.iss_retained,
        amount_cents: payload.service_gross_cents,
        deductions_cents: 0,
        service_code: values.service_code,
        taker_kind: taker_kind(values.taker),
        taker_document: &values.taker.document_digits,
    })?;
    push_tag(xml, "Assinatura", &sign_text(cert, &signed_text).map_err(sign_error)?);
    write_rps_key(xml, &values.key);
    push_tag(xml, "TipoRPS", "RPS");
    push_tag(xml, "DataEmissao", values.issue_date);
    push_tag(xml, "StatusRPS", "N");
    push_tag(xml, "TributacaoRPS", TAXED_IN_CITY);
    Ok(())
}

/// PIS and COFINS ended when CBS started. Their fields are mandatory in the schema and accept zero.
fn write_rps_amounts(xml: &mut String, payload: &NfseEmissionPayload, values: &RpsValues<'_>) {
    push_tag(xml, "ValorDeducoes", "0");
    push_tag(xml, "ValorPIS", "0");
    push_tag(xml, "ValorCOFINS", "0");
    push_tag(xml, "ValorINSS", "0");
    push_tag(xml, "ValorIR", &format_cents_decimal(payload.irrf_cents));
    push_tag(xml, "ValorCSLL", &format_cents_decimal(values.withheld_csll_cents));
    push_tag(xml, "CodigoServico", values.service_code);
    push_tag(xml, "AliquotaServicos", &rate_as_fraction(values.iss_rate_bps));
    push_tag(xml, "ISSRetido", if payload.iss_retained { "true" } else { "false" });
}

fn write_taker(xml: &mut String, taker: &TakerData) -> Result<(), NfseTransportError> {
    let tag = match taker_kind(taker) {
        TakerKind::Cnpj => "CNPJ",
        TakerKind::Cpf => "CPF",
    };
    xml.push_str("<CPFCNPJTomador>");
    push_tag(xml, tag, &taker.document_digits);
    xml.push_str("</CPFCNPJTomador>");
    let name: String = to_city_text(&taker.name).text.chars().take(MAX_NAME_CHARS).collect();
    push_tag(xml, "RazaoSocialTomador", name.trim_end());
    if taker_kind(taker) == TakerKind::Cnpj {
        let address = taker.address.as_ref().ok_or_else(|| missing("client address"))?;
        write_address(
            xml,
            &CityAddress::from_client(address).map_err(|_| missing("valid client address"))?,
        );
    }
    if let Some(email) = taker.email.as_deref().and_then(sendable_email) {
        push_tag(xml, "EmailTomador", &email);
    }
    Ok(())
}

fn write_address(xml: &mut String, address: &CityAddress) {
    xml.push_str("<EnderecoTomador>");
    push_tag(xml, "Logradouro", &address.street);
    push_tag(xml, "NumeroEndereco", &address.number);
    if !address.complement.is_empty() {
        push_tag(xml, "ComplementoEndereco", &address.complement);
    }
    push_tag(xml, "Bairro", &address.district);
    push_tag(xml, "Cidade", &address.city_ibge);
    push_tag(xml, "UF", &address.state);
    push_tag(xml, "CEP", &address.postal_code);
    xml.push_str("</EnderecoTomador>");
}

/// An e-mail the schema would refuse is left out: the note is valid without it.
pub(super) fn sendable_email(raw: &str) -> Option<String> {
    let email = raw.trim();
    let fits = !email.is_empty() && email.is_ascii() && email.len() <= MAX_EMAIL_CHARS && !email.contains(' ');
    fits.then(|| email.to_owned())
}

/// The fee goes as `ValorFinalCobrado`, which includes every tax (manual, p. 38), and the city divides it.
fn write_service(xml: &mut String, payload: &NfseEmissionPayload, values: &RpsValues<'_>) {
    // 8: only CSLL withheld. 0: nothing withheld (manual, p. 23).
    let withheld = if values.withheld_csll_cents > 0 { "8" } else { "0" };
    push_tag(
        xml,
        "Discriminacao",
        &to_city_multiline(&payload.service_description).text,
    );
    push_tag(xml, "RetencaoPisCofins", withheld);
    push_tag(
        xml,
        "ValorFinalCobrado",
        &format_cents_decimal(payload.service_gross_cents),
    );
    push_tag(xml, "ValorIPI", "0");
    push_tag(xml, "ExigibilidadeSuspensa", "0");
    push_tag(xml, "NBS", values.nbs);
    push_tag(xml, "cLocPrestacao", &payload.municipality_ibge);
    xml.push_str("<IBSCBS>");
    push_tag(xml, "finNFSe", "0");
    push_tag(xml, "indFinal", if values.personal_use { "1" } else { "0" });
    push_tag(xml, "cIndOp", values.c_ind_op);
    if let Some(sale) = values.public_sale {
        write_public_sale(xml, sale);
    }
    push_tag(xml, "indDest", "0");
    xml.push_str("<valores><trib><gIBSCBS>");
    push_tag(xml, "cClassTrib", values.c_class_trib);
    xml.push_str("</gIBSCBS></trib></valores></IBSCBS>");
}

fn write_public_sale(xml: &mut String, sale: &PublicSale) {
    push_tag(xml, "tpOper", &sale.kind);
    if let Some(key) = &sale.reference_key {
        xml.push_str("<gRefNFSe>");
        push_tag(xml, "refNFSe", key);
        xml.push_str("</gRefNFSe>");
    }
    push_tag(xml, "tpEnteGov", &sale.level);
}

/// Lookup of the notes issued for one RPS.
pub(super) fn build_signed_rps_lookup(
    issuer_cnpj: &str,
    key: &RpsKey,
    cert: &LoadedA1Certificate,
) -> Result<String, NfseTransportError> {
    let mut xml = open_root("PedidoConsultaNFe", issuer_cnpj);
    xml.push_str("</Cabecalho><Detalhe xmlns=\"\">");
    write_rps_key(&mut xml, key);
    xml.push_str("</Detalhe></PedidoConsultaNFe>");
    sign_message(cert, &xml)
}

/// Lookup of one note by its number.
pub(super) fn build_signed_note_lookup(
    issuer_cnpj: &str,
    registration: u64,
    note_number: u64,
    cert: &LoadedA1Certificate,
) -> Result<String, NfseTransportError> {
    let mut xml = open_root("PedidoConsultaNFe", issuer_cnpj);
    xml.push_str("</Cabecalho><Detalhe xmlns=\"\">");
    write_note_key(&mut xml, registration, note_number);
    xml.push_str("</Detalhe></PedidoConsultaNFe>");
    sign_message(cert, &xml)
}

/// Cancellation of one note. The layout has no field for the reason, which stays only in ActaZ.
pub(super) fn build_signed_cancellation(
    issuer_cnpj: &str,
    registration: u64,
    note_number: u64,
    cert: &LoadedA1Certificate,
) -> Result<String, NfseTransportError> {
    let signed_text = cancellation_signature_text(registration, note_number)?;
    let signature = sign_text(cert, &signed_text).map_err(sign_error)?;
    let mut xml = open_root("PedidoCancelamentoNFe", issuer_cnpj);
    push_tag(&mut xml, "transacao", "true");
    xml.push_str("</Cabecalho><Detalhe xmlns=\"\">");
    write_note_key(&mut xml, registration, note_number);
    push_tag(&mut xml, "AssinaturaCancelamento", &signature);
    xml.push_str("</Detalhe></PedidoCancelamentoNFe>");
    sign_message(cert, &xml)
}

/// Opens the message and leaves `<Cabecalho>` open after the sender's CNPJ.
fn open_root(root: &str, issuer_cnpj: &str) -> String {
    let mut xml = format!("<{root} {ROOT_NAMESPACES}><Cabecalho xmlns=\"\" Versao=\"2\"><CPFCNPJRemetente>");
    push_tag(&mut xml, "CNPJ", issuer_cnpj);
    xml.push_str("</CPFCNPJRemetente>");
    xml
}

fn write_rps_key(xml: &mut String, key: &RpsKey) {
    xml.push_str("<ChaveRPS>");
    push_tag(xml, "InscricaoPrestador", &key.registration().to_string());
    push_tag(xml, "SerieRPS", key.series());
    push_tag(xml, "NumeroRPS", &key.number().to_string());
    xml.push_str("</ChaveRPS>");
}

fn write_note_key(xml: &mut String, registration: u64, note_number: u64) {
    xml.push_str("<ChaveNFe>");
    push_tag(xml, "InscricaoPrestador", &registration.to_string());
    push_tag(xml, "NumeroNFe", &note_number.to_string());
    xml.push_str("</ChaveNFe>");
}

fn sign_message(cert: &LoadedA1Certificate, xml: &str) -> Result<String, NfseTransportError> {
    let signed = sign_xml_enveloped(cert, xml, "", RsaSha1).map_err(sign_error)?;
    if signed.len() > MAX_MESSAGE_BYTES {
        return Err(NfseTransportError::Config(
            "the message is larger than the city accepts".to_owned(),
        ));
    }
    Ok(signed)
}

fn sign_error(_: crate::services::certificates::CertificateError) -> NfseTransportError {
    NfseTransportError::Config("failed to sign the São Paulo message".to_owned())
}

fn taker_kind(taker: &TakerData) -> TakerKind {
    if taker.document_kind == "cnpj" {
        TakerKind::Cnpj
    } else {
        TakerKind::Cpf
    }
}

/// `tpAliquota` is a fraction with up to four decimals: 290 basis points become `0.029`.
fn rate_as_fraction(bps: i32) -> String {
    if bps == 0 {
        return "0.00".to_owned();
    }
    format!("0.{bps:04}").trim_end_matches('0').to_owned()
}

fn push_tag(xml: &mut String, name: &str, value: &str) {
    xml.push_str(&format!("<{name}>{}</{name}>", escape_xml(value)));
}

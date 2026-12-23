//! Groups of the national DPS, in the order of `tiposComplexos_v1.02.xsd` (#439, #459, ADR 0086).
//!
//! PIS and COFINS end where these notes start (`tax_start`), so no note carries them, the firm's own or withheld.

use super::client_details::ClientAddress;
use super::national_fields::{ApproximateTaxes, PublicSale};
use super::provider::NfseTransportError;
use super::xml::{DpsPayload, IbsCbsClassification, TakerData, VER_APLIC, require_cnpj, require_cpf};
use super::xml_text::{digits_only, format_cents_decimal, push_tag};

pub(super) fn write_dps_header(xml: &mut String, payload: &DpsPayload) {
    let series = format!("{:0>5}", digits_only(&payload.dps_series));
    push_tag(xml, "tpAmb", payload.environment.tp_amb());
    push_tag(xml, "dhEmi", &payload.issued_at_iso);
    push_tag(xml, "verAplic", VER_APLIC);
    push_tag(xml, "serie", &series);
    push_tag(xml, "nDPS", &payload.dps_number.max(1).to_string());
    push_tag(xml, "dCompet", &payload.competence_date);
    push_tag(xml, "tpEmit", "1");
    push_tag(xml, "finNFSe", "0");
    push_tag(xml, "cLocEmi", &digits_only(&payload.municipality_ibge));
}

pub(super) fn write_prestador(xml: &mut String, payload: &DpsPayload) -> Result<(), NfseTransportError> {
    let cnpj = require_cnpj(&payload.issuer_cnpj, "issuer")?;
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
    push_tag(xml, "opSimpNac", "1");
    push_tag(xml, "regEspTrib", &payload.reg_esp_trib);
    xml.push_str("</regTrib></prest>");
    Ok(())
}

pub(super) fn write_tomador(
    xml: &mut String,
    taker: &TakerData,
    address: Option<&ClientAddress>,
) -> Result<(), NfseTransportError> {
    xml.push_str("<toma>");
    if taker.document_kind == "cnpj" {
        let cnpj = require_cnpj(&taker.document_digits, "taker")?;
        push_tag(xml, "CNPJ", &cnpj);
    } else {
        let cpf = require_cpf(&taker.document_digits)?;
        push_tag(xml, "CPF", &cpf);
    }
    let trimmed_name: String = taker.name.trim().chars().take(150).collect();
    push_tag(xml, "xNome", &trimmed_name);
    if let Some(address) = address {
        write_address(xml, address);
    }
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

fn write_address(xml: &mut String, address: &ClientAddress) {
    xml.push_str("<end><endNac>");
    push_tag(xml, "cMun", &address.city_ibge);
    push_tag(xml, "CEP", &address.postal_code);
    xml.push_str("</endNac>");
    push_tag(xml, "xLgr", &address.street);
    push_tag(xml, "nro", &address.number);
    if !address.complement.is_empty() {
        push_tag(xml, "xCpl", &address.complement);
    }
    push_tag(xml, "xBairro", &address.district);
    xml.push_str("</end>");
}

pub(super) fn write_servico(xml: &mut String, payload: &DpsPayload) {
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
    if let Some(nbs) = payload.nbs_code.as_deref().filter(|v| digits_only(v).len() == 9) {
        push_tag(xml, "cNBS", &digits_only(nbs));
    }
    let desc: String = payload.service_description.trim().chars().take(2000).collect();
    push_tag(xml, "xDescServ", &desc);
    xml.push_str("</cServ></serv>");
}

pub(super) fn write_valores(xml: &mut String, payload: &DpsPayload) {
    xml.push_str("<valores><vServPrest>");
    push_tag(xml, "vServ", &format_cents_decimal(payload.service_cents));
    xml.push_str("</vServPrest><trib>");
    write_trib_mun(xml, payload);
    write_federal_withholding(xml, payload);
    write_total_taxes(xml, &payload.approximate);
    xml.push_str("</trib></valores>");
}

/// CSLL withheld alone is type 8, and the type goes in the group of PIS and COFINS, whose code 00 is "none" (NT 007;
/// E0720, E0724).
fn write_federal_withholding(xml: &mut String, payload: &DpsPayload) {
    if payload.irrf_cents <= 0 && payload.csll_cents <= 0 {
        return;
    }
    xml.push_str("<tribFed>");
    if payload.csll_cents > 0 {
        xml.push_str("<piscofins><CST>00</CST><tpRetPisCofins>8</tpRetPisCofins></piscofins>");
    }
    if payload.irrf_cents > 0 {
        push_tag(xml, "vRetIRRF", &format_cents_decimal(payload.irrf_cents));
    }
    if payload.csll_cents > 0 {
        push_tag(xml, "vRetCSLL", &format_cents_decimal(payload.csll_cents));
    }
    xml.push_str("</tribFed>");
}

/// The rate (`pAliq`) never goes: the national system applies the city's own one. It is refused where the city has an
/// active agreement (E0617) and under a special regime (E0604), which also excludes withholding (E0588).
fn write_trib_mun(xml: &mut String, payload: &DpsPayload) {
    let withheld = payload.iss_retained && payload.reg_esp_trib == "0";
    xml.push_str("<tribMun>");
    push_tag(xml, "tribISSQN", "1");
    push_tag(xml, "tpRetISSQN", if withheld { "2" } else { "1" });
    xml.push_str("</tribMun>");
}

/// Lei 12.741/2012. `<indTotTrib>` is refused for every regime ActaZ issues for (E0712, E0713).
fn write_total_taxes(xml: &mut String, shares: &ApproximateTaxes) {
    let percent = |bps: i32| format_cents_decimal(i64::from(bps));
    xml.push_str("<totTrib><pTotTrib>");
    push_tag(xml, "pTotTribFed", &percent(shares.federal_bps));
    push_tag(xml, "pTotTribEst", &percent(shares.state_bps));
    push_tag(xml, "pTotTribMun", &percent(shares.city_bps));
    xml.push_str("</pTotTrib></totTrib>");
}

pub(super) fn write_ibscbs(
    xml: &mut String,
    ibscbs: &IbsCbsClassification,
    sale: Option<&PublicSale>,
) -> Result<(), NfseTransportError> {
    let c_ind_op = digits_only(&ibscbs.c_ind_op);
    let cst = digits_only(&ibscbs.cst);
    let c_class_trib = digits_only(&ibscbs.c_class_trib);
    if c_ind_op.len() != 6 || cst.len() != 3 || c_class_trib.len() != 6 || !c_class_trib.starts_with(&cst) {
        return Err(NfseTransportError::Config(
            "invalid IBS/CBS classification (cIndOp/CST/cClassTrib)".to_owned(),
        ));
    }
    xml.push_str("<IBSCBS>");
    push_tag(xml, "cIndOp", &c_ind_op);
    if let Some(sale) = sale {
        push_tag(xml, "tpOper", &sale.kind);
        if let Some(key) = &sale.reference_key {
            xml.push_str("<gRefNFSe>");
            push_tag(xml, "refNFSe", key);
            xml.push_str("</gRefNFSe>");
        }
        push_tag(xml, "tpEnteGov", &sale.level);
    }
    xml.push_str("<valores><trib>");
    push_tag(xml, "CST", &cst);
    push_tag(xml, "cClassTrib", &c_class_trib);
    // A taxed code carries the group, which may be empty (E0960 of Anexo VI; NT 009, item 2.16).
    xml.push_str("<gIBSCBS></gIBSCBS></trib></valores></IBSCBS>");
    Ok(())
}

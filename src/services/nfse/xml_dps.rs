//! Groups of the national DPS, in the order of `tiposComplexos_v1.02.xsd` (#439, #459, ADR 0086).
//!
//! Nota Técnica SE/CGNFS-e nº 007 v1.0 (2026-02-07): the withheld social contributions (CSRF = PIS + COFINS +
//! CSLL) are summed in `<vRetCSLL>`. `<vPis>` and `<vCofins>` only carry the firm's own taxes.

use super::client_details::ClientAddress;
use super::national_fields::{ApproximateTaxes, PublicSale};
use super::own_taxes::OwnTaxes;
use super::provider::NfseTransportError;
use super::xml::{DpsPayload, IbsCbsClassification, TakerData, VER_APLIC, require_cnpj, require_cpf};
use super::xml_text::{digits_only, format_bps_rate, format_cents_decimal, push_tag};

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

pub(super) fn write_valores(xml: &mut String, payload: &DpsPayload) -> Result<(), NfseTransportError> {
    xml.push_str("<valores><vServPrest>");
    push_tag(xml, "vServ", &format_cents_decimal(payload.service_gross_cents));
    xml.push_str("</vServPrest><trib>");
    write_trib_mun(xml, payload);
    write_trib_fed(xml, payload)?;
    write_total_taxes(xml, payload.national.approximate)?;
    xml.push_str("</trib></valores>");
    Ok(())
}

/// The rate (`pAliq`) never goes: the national system applies the city's own one. It is refused outside Simples where
/// the city has an active agreement (E0617), in Simples when nothing is withheld (E0625, E0631), and under a special
/// regime (E0604), which also excludes withholding (E0588).
fn write_trib_mun(xml: &mut String, payload: &DpsPayload) {
    let withheld = payload.iss_retained && payload.reg_esp_trib == "0";
    xml.push_str("<tribMun>");
    push_tag(xml, "tribISSQN", "1");
    push_tag(xml, "tpRetISSQN", if withheld { "2" } else { "1" });
    xml.push_str("</tribMun>");
}

/// The firm's own PIS and COFINS (E0694, E0696), the withheld income tax, and the withheld contributions, which NT 007
/// sums in `<vRetCSLL>` with `<tpRetPisCofins>` 3 (E0720, E0724).
fn write_trib_fed(xml: &mut String, payload: &DpsPayload) -> Result<(), NfseTransportError> {
    let own = payload.national.own_taxes.as_ref();
    if payload.op_simp_nac == "3" || (own.is_none() && payload.irrf_cents <= 0 && payload.csrf_cents <= 0) {
        return Ok(());
    }
    xml.push_str("<tribFed>");
    write_pis_cofins(xml, own, payload.csrf_cents > 0)?;
    if payload.irrf_cents > 0 {
        push_tag(xml, "vRetIRRF", &format_cents_decimal(payload.irrf_cents));
    }
    if payload.csrf_cents > 0 {
        push_tag(xml, "vRetCSLL", &format_cents_decimal(payload.csrf_cents));
    }
    xml.push_str("</tribFed>");
    Ok(())
}

/// CST 01 is the operation taxed at the basic rate; 00 is none.
fn write_pis_cofins(
    xml: &mut String,
    own: Option<&OwnTaxes>,
    contributions_withheld: bool,
) -> Result<(), NfseTransportError> {
    if own.is_none() && !contributions_withheld {
        return Ok(());
    }
    xml.push_str("<piscofins>");
    push_tag(xml, "CST", if own.is_some() { "01" } else { "00" });
    if let Some(own) = own {
        push_tag(xml, "vBCPisCofins", &format_cents_decimal(own.base_cents));
        push_tag(xml, "pAliqPis", &format_bps_rate(own.pis_rate_bps)?);
        push_tag(xml, "pAliqCofins", &format_bps_rate(own.cofins_rate_bps)?);
        push_tag(xml, "vPis", &format_cents_decimal(own.pis_cents));
        push_tag(xml, "vCofins", &format_cents_decimal(own.cofins_cents));
    }
    push_tag(xml, "tpRetPisCofins", if contributions_withheld { "3" } else { "0" });
    xml.push_str("</piscofins>");
    Ok(())
}

/// Lei 12.741/2012. `<indTotTrib>` is refused for every regime ActaZ issues for (E0712, E0713).
fn write_total_taxes(xml: &mut String, approximate: Option<ApproximateTaxes>) -> Result<(), NfseTransportError> {
    let percent = |bps: i32| format_cents_decimal(i64::from(bps));
    xml.push_str("<totTrib>");
    match approximate {
        Some(ApproximateTaxes::Simples { rate_bps }) => push_tag(xml, "pTotTribSN", &percent(rate_bps)),
        Some(ApproximateTaxes::Shares {
            federal_bps,
            state_bps,
            city_bps,
        }) => {
            xml.push_str("<pTotTrib>");
            push_tag(xml, "pTotTribFed", &percent(federal_bps));
            push_tag(xml, "pTotTribEst", &percent(state_bps));
            push_tag(xml, "pTotTribMun", &percent(city_bps));
            xml.push_str("</pTotTrib>");
        }
        None => {
            return Err(NfseTransportError::Config(
                "missing approximate total taxes (Lei 12.741/2012)".to_owned(),
            ));
        }
    }
    xml.push_str("</totTrib>");
    Ok(())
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
    // NT 009, item 2.16: exempt and untaxed codes go without the operation code and the tax group (E0859, E0961).
    // Every other code carries the group, which may be empty (E0960 of Anexo VI; Anexo I has no such rule yet).
    let taxed = !matches!(cst.as_str(), "400" | "410" | "820");
    if taxed {
        push_tag(xml, "cIndOp", &c_ind_op);
    }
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
    if taxed {
        xml.push_str("<gIBSCBS></gIBSCBS>");
    }
    xml.push_str("</trib></valores></IBSCBS>");
    Ok(())
}

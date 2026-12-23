//! Groups of the national DPS, in the order of `tiposComplexos_v1.02.xsd` (#439, #459, ADR 0086).
//!
//! Nota Técnica SE/CGNFS-e nº 007 v1.0 (2026-02-07): the withheld social contributions (CSRF = PIS + COFINS +
//! CSLL) are summed in `<vRetCSLL>`. `<vPis>` and `<vCofins>` only carry the firm's own taxes.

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

pub(super) fn write_tomador(xml: &mut String, taker: &TakerData) -> Result<(), NfseTransportError> {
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

pub(super) fn write_ibscbs(xml: &mut String, ibscbs: &IbsCbsClassification) -> Result<(), NfseTransportError> {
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
    xml.push_str("<valores><trib>");
    push_tag(xml, "CST", &cst);
    push_tag(xml, "cClassTrib", &c_class_trib);
    if taxed {
        xml.push_str("<gIBSCBS></gIBSCBS>");
    }
    xml.push_str("</trib></valores></IBSCBS>");
    Ok(())
}

//! The provider-agnostic payload of one emission, built from the invoice, the settings and the answers of the person who
//! confirms it (#439, #459, ADR 0086).

use crate::models::deadline_workflow::invalid;

use super::contract::EmissionCheck;
use super::fixed_iss::form_to_send;
use super::issuance::current_sao_paulo_iso;
use super::issuance_checks::claim_check;
use super::issuance_store::ClaimInput;
use super::national_fields::national_fields;
use super::preview::{InvoiceForNfse, resolved_service_description};
use super::provider::{NfseEmissionPayload, NfseEnvironment};
use super::settings::{FirmNfseSettings, MunicipalTaxSettings};

fn resolve_regime_and_ibscbs(
    inv: &InvoiceForNfse,
    settings: &FirmNfseSettings,
) -> laravel::Result<(String, String, Option<super::xml::IbsCbsClassification>)> {
    let op_simp = settings.op_simp_nac.clone().ok_or_else(|| {
        invalid(
            "op_simp_nac",
            "Configure o enquadramento tributário nas definições de NFS-e.",
        )
    })?;
    let reg_esp = if inv.firm_iss_fixo && op_simp == "1" {
        "6".to_owned()
    } else {
        settings.reg_esp_trib.clone()
    };
    let ibscbs = (op_simp == "1").then(|| settings.ibscbs_classification()).flatten();
    Ok((op_simp, reg_esp, ibscbs))
}

pub(super) fn build_emission_payload(
    req: &ClaimInput<'_>,
    series: &str,
    number: i64,
    env: &str,
) -> laravel::Result<NfseEmissionPayload> {
    let (inv, settings) = (req.inv, req.settings);
    let (op_simp_nac, reg_esp_trib, ibscbs) = resolve_regime_and_ibscbs(inv, settings)?;
    let (municipality_ibge, issuer_cnpj, competence_date) = resolve_required_payload_fields(inv, settings)?;
    let (service_description, issued_at_iso) = (resolved_service_description(inv), current_sao_paulo_iso());
    let check = claim_check(req, &service_description, &issued_at_iso);
    let iss_retained = inv.iss_cents > 0 && !check.fixed_iss;
    Ok(NfseEmissionPayload {
        service_date: check.service_day().map(str::to_owned),
        municipal_tax: municipal_tax(&check),
        national: national_fields(&check),
        environment: NfseEnvironment::from_db(env),
        issued_at_iso,
        competence_date,
        document_series: series.to_owned(),
        document_number: number,
        municipality_ibge,
        issuer_cnpj,
        municipal_registration: settings.municipal_registration.clone(),
        op_simp_nac,
        reg_esp_trib,
        taker: req.taker.clone(),
        national_service_code: settings.national_service_code.clone(),
        municipal_service_code: settings.municipal_service_code.clone(),
        nbs_code: settings.nbs_code.clone(),
        ibscbs,
        service_description,
        service_gross_cents: inv.gross_cents,
        iss_retained,
        iss_rate_bps: resolve_payload_iss_rate(settings.iss_rate_bps, iss_retained)?,
        irrf_cents: inv.irrf_cents,
        csll_cents: inv.csll_cents,
        csrf_cents: inv.csrf_cents,
    })
}

fn municipal_tax(check: &EmissionCheck<'_>) -> MunicipalTaxSettings {
    MunicipalTaxSettings {
        fixed_iss_form: check.fixed_iss.then(|| form_to_send(check).ok()).flatten(),
        ..check.settings.municipal_tax()
    }
}

fn resolve_required_payload_fields(
    inv: &InvoiceForNfse,
    settings: &FirmNfseSettings,
) -> laravel::Result<(String, String, String)> {
    let ibge = required_setting_digits(
        settings.municipality_ibge.as_deref(),
        7,
        "municipality_ibge",
        "Informe o código IBGE do município (7 dígitos) nas configurações de NFS-e.",
    )?;
    let cnpj = required_setting_digits(
        settings.cnpj.as_deref(),
        14,
        "cnpj",
        "Informe o CNPJ do escritório nas configurações de NFS-e.",
    )?;
    let comp = inv
        .competence_month
        .get(..10)
        .ok_or_else(|| invalid("nfse", "A data de competência da fatura é inválida."))?
        .to_owned();
    Ok((ibge, cnpj, comp))
}

fn required_setting_digits(raw: Option<&str>, expected_len: usize, field: &str, msg: &str) -> laravel::Result<String> {
    let Some(val) = raw.map(str::trim).filter(|v| v.len() == expected_len) else {
        return Err(invalid(field, msg));
    };
    Ok(val.to_owned())
}

fn resolve_payload_iss_rate(configured: Option<i32>, iss_retained: bool) -> laravel::Result<Option<i32>> {
    if iss_retained && configured.is_none_or(|r| r <= 0) {
        return Err(invalid(
            "iss_rate_bps",
            "Informe a alíquota de ISS na \"Configuração de ISS\", em Configurações fiscais, quando houver ISS retido.",
        ));
    }
    Ok(configured)
}

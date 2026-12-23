//! The NFS-e settings form as the firm's administrator sends it (#439, #459, ADR 0086).

use crate::services::nfse::{TaxRulesInput, UpdateNfseSettingsInput};

use super::{field_error, parse_iss_retention_percent};

#[laravel::input]
#[validate(authenticated)]
pub(super) struct NfseSettingsInput {
    pub enabled: bool,
    pub environment: String,
    pub confirm_production: bool,
    pub cnpj: Option<String>,
    pub municipal_registration: Option<String>,
    pub municipality_ibge: Option<String>,
    pub municipality_convenio: Option<String>,
    pub formerly_simples_migrated: Option<bool>,
    pub op_simp_nac: Option<String>,
    pub reg_ap_trib_sn: Option<String>,
    pub reg_esp_trib: Option<String>,
    pub national_service_code: Option<String>,
    pub municipal_service_code: Option<String>,
    pub nbs_code: Option<String>,
    pub ibscbs_c_ind_op: Option<String>,
    pub ibscbs_cst: Option<String>,
    pub ibscbs_c_class_trib: Option<String>,
    pub iss_rate_percent: Option<String>,
    pub rps_taxation: Option<String>,
    pub own_pis_rate_percent: Option<String>,
    pub own_cofins_rate_percent: Option<String>,
    /// How a Simples firm pays IBS/CBS from 2027.
    pub reg_ap_ibscbs_sn: Option<String>,
    pub confirm_ibscbs_reduction: Option<bool>,
    pub own_tax_base: Option<String>,
    pub simples_effective_rate_percent: Option<String>,
    pub simples_effective_rate_month: Option<String>,
    pub approx_federal_percent: Option<String>,
    pub approx_state_percent: Option<String>,
    pub approx_city_percent: Option<String>,
    pub approx_source: Option<String>,
    pub approx_source_date: Option<String>,
    pub dps_series: Option<String>,
    pub next_dps_number: Option<i64>,
}

fn parse_optional_rate(raw: Option<&str>, field: &str) -> laravel::Result<Option<i32>> {
    let Some(raw) = raw.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    parse_iss_retention_percent(raw)
        .map(Some)
        .ok_or_else(|| field_error(field, "Informe uma alíquota válida (ex.: 2,00)."))
}

pub(super) fn into_settings_input(input: NfseSettingsInput) -> laravel::Result<UpdateNfseSettingsInput> {
    let iss_rate_bps = parse_optional_rate(input.iss_rate_percent.as_deref(), "iss_rate_percent")?;
    let own_pis_rate_bps = parse_optional_rate(input.own_pis_rate_percent.as_deref(), "own_pis_rate_percent")?;
    let own_cofins_rate_bps = parse_optional_rate(input.own_cofins_rate_percent.as_deref(), "own_cofins_rate_percent")?;
    let tax_rules = tax_rules_input(&input)?;
    Ok(UpdateNfseSettingsInput {
        enabled: input.enabled,
        environment: input.environment,
        confirm_production: input.confirm_production,
        cnpj: input.cnpj,
        municipal_registration: input.municipal_registration,
        municipality_ibge: input.municipality_ibge,
        municipality_convenio: input.municipality_convenio.unwrap_or_else(|| "desconhecido".to_owned()),
        formerly_simples_migrated: input.formerly_simples_migrated.unwrap_or(false),
        op_simp_nac: input.op_simp_nac,
        reg_ap_trib_sn: input.reg_ap_trib_sn,
        reg_esp_trib: input.reg_esp_trib.unwrap_or_else(|| "0".to_owned()),
        national_service_code: input.national_service_code,
        municipal_service_code: input.municipal_service_code,
        nbs_code: input.nbs_code,
        ibscbs_c_ind_op: input.ibscbs_c_ind_op,
        ibscbs_cst: input.ibscbs_cst,
        ibscbs_c_class_trib: input.ibscbs_c_class_trib,
        iss_rate_bps,
        rps_taxation: input.rps_taxation,
        own_pis_rate_bps,
        own_cofins_rate_bps,
        tax_rules,
        dps_series: input.dps_series,
        next_dps_number: input.next_dps_number,
    })
}

fn tax_rules_input(input: &NfseSettingsInput) -> laravel::Result<TaxRulesInput> {
    let rate = |raw: &Option<String>, field: &str| parse_optional_rate(raw.as_deref(), field);
    Ok(TaxRulesInput {
        reg_ap_ibscbs_sn: input.reg_ap_ibscbs_sn.clone(),
        confirm_ibscbs_reduction: input.confirm_ibscbs_reduction.unwrap_or(false),
        own_tax_base: input.own_tax_base.clone(),
        simples_effective_rate_bps: rate(&input.simples_effective_rate_percent, "simples_effective_rate_percent")?,
        simples_effective_rate_month: input.simples_effective_rate_month.clone(),
        approx_federal_bps: rate(&input.approx_federal_percent, "approx_federal_percent")?,
        approx_state_bps: rate(&input.approx_state_percent, "approx_state_percent")?,
        approx_city_bps: rate(&input.approx_city_percent, "approx_city_percent")?,
        approx_source: input.approx_source.clone(),
        approx_source_date: input.approx_source_date.clone(),
    })
}

//! Format checks of the NFS-e settings form, before anything is stored (#439, ADR 0086).

use crate::models::deadline_workflow::invalid;
use crate::support::br_documents::parse_cnpj;

use super::settings::{FirmNfseSettings, UpdateNfseSettingsInput};
use super::tax_rules::{TaxRules, validate_tax_rules};

pub(super) struct ValidatedSettings {
    pub enabled: bool,
    pub environment: String,
    pub confirm_production: bool,
    pub cnpj: Option<String>,
    pub municipal_registration: Option<String>,
    pub municipality_ibge: Option<String>,
    pub municipality_convenio: String,
    pub formerly_simples_migrated: bool,
    pub op_simp_nac: Option<String>,
    pub reg_ap_trib_sn: Option<String>,
    pub reg_esp_trib: String,
    pub national_service_code: Option<String>,
    pub municipal_service_code: Option<String>,
    pub nbs_code: Option<String>,
    pub ibscbs_c_ind_op: Option<String>,
    pub ibscbs_cst: Option<String>,
    pub ibscbs_c_class_trib: Option<String>,
    pub iss_rate_bps: Option<i32>,
    pub rps_taxation: Option<String>,
    pub own_pis_rate_bps: Option<i32>,
    pub own_cofins_rate_bps: Option<i32>,
    pub confirm_ibscbs_reduction: bool,
    pub tax_rules: TaxRules,
    pub dps_series: Option<String>,
    pub next_dps_number: Option<i64>,
}

impl ValidatedSettings {
    /// The settings as they would be stored, for the provider's own checks.
    pub(super) fn as_settings(&self, firm_id: i64) -> FirmNfseSettings {
        FirmNfseSettings {
            enabled: self.enabled,
            environment: self.environment.clone(),
            cnpj: self.cnpj.clone(),
            municipal_registration: self.municipal_registration.clone(),
            municipality_ibge: self.municipality_ibge.clone(),
            municipality_convenio: self.municipality_convenio.clone(),
            formerly_simples_migrated: self.formerly_simples_migrated,
            op_simp_nac: self.op_simp_nac.clone(),
            reg_ap_trib_sn: self.reg_ap_trib_sn.clone(),
            reg_esp_trib: self.reg_esp_trib.clone(),
            national_service_code: self.national_service_code.clone(),
            municipal_service_code: self.municipal_service_code.clone(),
            nbs_code: self.nbs_code.clone(),
            ibscbs_c_ind_op: self.ibscbs_c_ind_op.clone(),
            ibscbs_cst: self.ibscbs_cst.clone(),
            ibscbs_c_class_trib: self.ibscbs_c_class_trib.clone(),
            iss_rate_bps: self.iss_rate_bps,
            rps_taxation: self.rps_taxation.clone(),
            own_pis_rate_bps: self.own_pis_rate_bps,
            own_cofins_rate_bps: self.own_cofins_rate_bps,
            tax_rules: self.tax_rules.clone(),
            dps_series: self.dps_series.clone(),
            ..FirmNfseSettings::empty_for(firm_id)
        }
    }
}

fn validate_env_and_convenio(env: &str, convenio: &str) -> laravel::Result<()> {
    if !matches!(env, "homologacao" | "producao") {
        return Err(invalid("environment", "Selecione Homologação ou Produção."));
    }
    if !matches!(convenio, "desconhecido" | "emissor_nacional" | "emissor_proprio") {
        return Err(invalid("municipality_convenio", "Convênio municipal inválido."));
    }
    Ok(())
}

pub(super) fn validate_settings_input(input: UpdateNfseSettingsInput) -> laravel::Result<ValidatedSettings> {
    validate_env_and_convenio(&input.environment, &input.municipality_convenio)?;
    let cnpj = parse_optional_cnpj(input.cnpj.as_deref())?;
    let municipality_ibge = parse_optional_ibge(input.municipality_ibge.as_deref())?;
    let (op_simp_nac, reg_ap_trib_sn, reg_esp_trib) = validate_regime(&input)?;
    let (national_service_code, nbs_code, dps_series) = validate_codes(&input)?;
    let (ibscbs_c_ind_op, ibscbs_cst, ibscbs_c_class_trib) = validate_ibscbs(&input)?;
    validate_iss_and_sequence(input.iss_rate_bps, input.next_dps_number)?;
    validate_own_rate("own_pis_rate_percent", input.own_pis_rate_bps)?;
    validate_own_rate("own_cofins_rate_percent", input.own_cofins_rate_bps)?;
    let tax_rules = validate_tax_rules(&input.tax_rules)?;
    Ok(ValidatedSettings {
        enabled: input.enabled,
        environment: input.environment,
        confirm_production: input.confirm_production,
        cnpj,
        municipal_registration: clean_opt(input.municipal_registration.as_deref(), 32),
        municipality_ibge,
        municipality_convenio: input.municipality_convenio,
        formerly_simples_migrated: input.formerly_simples_migrated,
        op_simp_nac,
        reg_ap_trib_sn,
        reg_esp_trib,
        national_service_code,
        municipal_service_code: clean_opt(input.municipal_service_code.as_deref(), 20),
        nbs_code,
        ibscbs_c_ind_op,
        ibscbs_cst,
        ibscbs_c_class_trib,
        iss_rate_bps: input.iss_rate_bps,
        rps_taxation: clean_opt(input.rps_taxation.as_deref(), 1),
        own_pis_rate_bps: input.own_pis_rate_bps,
        own_cofins_rate_bps: input.own_cofins_rate_bps,
        confirm_ibscbs_reduction: input.tax_rules.confirm_ibscbs_reduction,
        tax_rules,
        dps_series,
        next_dps_number: input.next_dps_number,
    })
}

fn validate_iss_and_sequence(iss_rate_bps: Option<i32>, next_dps_number: Option<i64>) -> laravel::Result<()> {
    if let Some(bps) = iss_rate_bps
        && !(0..=999).contains(&bps)
    {
        return Err(invalid(
            "iss_rate_bps",
            "Informe uma alíquota de ISS entre 0,00% e 9,99% (limite TSDec1V2 do layout oficial).",
        ));
    }
    if let Some(num) = next_dps_number
        && num < 1
    {
        return Err(invalid(
            "next_dps_number",
            "O próximo número da DPS/RPS deve ser um inteiro positivo (>= 1).",
        ));
    }
    Ok(())
}

fn validate_own_rate(field: &str, bps: Option<i32>) -> laravel::Result<()> {
    if bps.is_some_and(|bps| !(0..=999).contains(&bps)) {
        return Err(invalid(field, "Informe uma alíquota entre 0,00% e 9,99%."));
    }
    Ok(())
}

fn validate_ibscbs(
    input: &UpdateNfseSettingsInput,
) -> laravel::Result<(Option<String>, Option<String>, Option<String>)> {
    let c_ind_op = parse_fixed_digits(
        input.ibscbs_c_ind_op.as_deref(),
        6,
        "ibscbs_c_ind_op",
        "O código indicador da operação IBS/CBS (cIndOp) deve ter 6 dígitos.",
    )?;
    let cst = parse_fixed_digits(
        input.ibscbs_cst.as_deref(),
        3,
        "ibscbs_cst",
        "O CST IBS/CBS deve ter 3 dígitos.",
    )?;
    let c_class_trib = parse_fixed_digits(
        input.ibscbs_c_class_trib.as_deref(),
        6,
        "ibscbs_c_class_trib",
        "O código de classificação tributária IBS/CBS (cClassTrib) deve ter 6 dígitos.",
    )?;
    let count = usize::from(c_ind_op.is_some()) + usize::from(cst.is_some()) + usize::from(c_class_trib.is_some());
    if count != 0 && count != 3 {
        return Err(invalid(
            "ibscbs_c_class_trib",
            "Para informar IBS/CBS, preencha os três campos (cIndOp, CST e cClassTrib) ou deixe todos em branco.",
        ));
    }
    if let (Some(c), Some(cls)) = (cst.as_deref(), c_class_trib.as_deref())
        && !cls.starts_with(c)
    {
        return Err(invalid(
            "ibscbs_c_class_trib",
            "Os 3 primeiros dígitos do cClassTrib devem coincidir com o CST IBS/CBS (regra E0959).",
        ));
    }
    Ok((c_ind_op, cst, c_class_trib))
}

fn parse_optional_cnpj(raw: Option<&str>) -> laravel::Result<Option<String>> {
    let Some(value) = raw.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    parse_cnpj(value)
        .map(Some)
        .ok_or_else(|| invalid("cnpj", "Informe um CNPJ válido do escritório (14 dígitos)."))
}

fn parse_optional_ibge(raw: Option<&str>) -> laravel::Result<Option<String>> {
    let Some(value) = raw.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let digits: String = value.chars().filter(char::is_ascii_digit).collect();
    if digits.len() != 7 {
        return Err(invalid(
            "municipality_ibge",
            "Informe o código IBGE do município com 7 dígitos.",
        ));
    }
    Ok(Some(digits))
}

fn validate_regime(input: &UpdateNfseSettingsInput) -> laravel::Result<(Option<String>, Option<String>, String)> {
    let op_simp = input
        .op_simp_nac
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned);
    if let Some(ref val) = op_simp
        && !matches!(val.as_str(), "1" | "3")
    {
        return Err(invalid(
            "op_simp_nac",
            "Selecione Não Optante ou Simples Nacional (ME/EPP).",
        ));
    }
    if !matches!(input.reg_esp_trib.as_str(), "0" | "6") {
        return Err(invalid(
            "reg_esp_trib",
            "Selecione Nenhum ou Sociedade de Profissionais (ISS fixo).",
        ));
    }
    let reg_ap = validate_reg_ap_sn(op_simp.as_deref(), input.reg_ap_trib_sn.as_deref(), &input.reg_esp_trib)?;
    Ok((op_simp, reg_ap, input.reg_esp_trib.clone()))
}

fn validate_reg_ap_sn(
    op_simp: Option<&str>,
    raw_reg_ap: Option<&str>,
    reg_esp_trib: &str,
) -> laravel::Result<Option<String>> {
    if op_simp != Some("3") {
        return Ok(None);
    }
    if reg_esp_trib != "0" {
        return Err(invalid(
            "reg_esp_trib",
            "Escritório de advocacia no Simples Nacional não recolhe ISS fixo: o art. 18, § 22-A, da LC 123/2006 só vale para escritórios contábeis. Selecione 'Nenhum'.",
        ));
    }
    let Some(code) = raw_reg_ap.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if !matches!(code, "1" | "2" | "3") {
        return Err(invalid(
            "reg_ap_trib_sn",
            "Regime de apuração do Simples Nacional inválido.",
        ));
    }
    Ok(Some(code.to_owned()))
}

fn validate_codes(
    input: &UpdateNfseSettingsInput,
) -> laravel::Result<(Option<String>, Option<String>, Option<String>)> {
    let c_trib = parse_fixed_digits(
        input.national_service_code.as_deref(),
        6,
        "national_service_code",
        "Informe o código de tributação nacional com 6 dígitos.",
    )?;
    let nbs = parse_fixed_digits(
        input.nbs_code.as_deref(),
        9,
        "nbs_code",
        "O código NBS deve ter exatamente 9 dígitos.",
    )?;
    let series = match input.dps_series.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        Some(raw) => {
            let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
            let numeric = digits.parse::<u32>().ok().unwrap_or(0);
            if digits.is_empty() || digits.len() > 5 || !(1..=89_999).contains(&numeric) {
                return Err(invalid(
                    "dps_series",
                    "Informe a série da DPS/RPS entre 00001 e 89999 (séries 90000+ são reservadas).",
                ));
            }
            Some(format!("{digits:0>5}"))
        }
        None => None,
    };
    Ok((c_trib, nbs, series))
}

fn parse_fixed_digits(raw: Option<&str>, len: usize, field: &str, message: &str) -> laravel::Result<Option<String>> {
    let Some(value) = raw.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let digits: String = value.chars().filter(char::is_ascii_digit).collect();
    if digits.len() != len {
        return Err(invalid(field, message));
    }
    Ok(Some(digits))
}

fn clean_opt(raw: Option<&str>, max_chars: usize) -> Option<String> {
    raw.map(str::trim)
        .filter(|v| !v.is_empty())
        .map(|v| v.chars().take(max_chars).collect())
}

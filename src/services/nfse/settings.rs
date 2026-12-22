//! Firm NFS-e issuer settings with no hardcoded municipal/regime/code defaults (#439, ADR 0086).

use laravel::db;
use serde::Serialize;
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::{Firm, FirmPolicy, User, record_activity};
use crate::support::br_documents::parse_cnpj;

use super::routing::{MunicipalityConvenio, ProviderRoute, ProviderRoutingInput, resolve_provider};

/// Stored firm-level NFS-e emitter settings. All fiscal parameters are per-firm settings; none are hardcoded.
#[derive(Clone, Debug, Serialize, db::FromRow)]
pub struct FirmNfseSettings {
    pub firm_id: i64,
    pub enabled: bool,
    pub environment: String,
    pub production_confirmed_at: Option<String>,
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
    pub iss_rate_bps: Option<i32>,
    pub dps_series: Option<String>,
    pub next_dps_number: i64,
}

impl FirmNfseSettings {
    pub fn empty_for(firm_id: i64) -> Self {
        Self {
            firm_id,
            enabled: false,
            environment: "homologacao".to_owned(),
            production_confirmed_at: None,
            cnpj: None,
            municipal_registration: None,
            municipality_ibge: None,
            municipality_convenio: MunicipalityConvenio::Desconhecido.as_db().to_owned(),
            formerly_simples_migrated: false,
            op_simp_nac: None,
            reg_ap_trib_sn: None,
            reg_esp_trib: "0".to_owned(),
            national_service_code: None,
            municipal_service_code: None,
            nbs_code: None,
            iss_rate_bps: None,
            dps_series: None,
            next_dps_number: 1,
        }
    }

    pub fn resolve_route(&self, legal_form: &str, sao_paulo_provider_available: bool) -> ProviderRoute {
        resolve_provider(ProviderRoutingInput {
            legal_form,
            municipality_ibge: self.municipality_ibge.as_deref(),
            op_simp_nac: self.op_simp_nac.as_deref(),
            municipality_convenio: MunicipalityConvenio::from_db(&self.municipality_convenio),
            formerly_simples_migrated: self.formerly_simples_migrated,
            sao_paulo_provider_available,
        })
    }
}

pub struct UpdateNfseSettingsInput {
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
    pub iss_rate_bps: Option<i32>,
    pub dps_series: Option<String>,
}

pub async fn get_settings(firm_id: i64) -> laravel::Result<FirmNfseSettings> {
    let row = db::query!(
        "SELECT firm_id, enabled, environment, production_confirmed_at::text AS production_confirmed_at,
                cnpj, municipal_registration, municipality_ibge, municipality_convenio,
                formerly_simples_migrated, op_simp_nac, reg_ap_trib_sn, reg_esp_trib,
                national_service_code, municipal_service_code, nbs_code, iss_rate_bps, dps_series, next_dps_number
         FROM firm_nfse_settings WHERE firm_id = {firm_id}"
    )
    .select_one_as::<FirmNfseSettings>()
    .await?;
    Ok(row.unwrap_or_else(|| FirmNfseSettings::empty_for(firm_id)))
}

/// Administrator-only update of NFS-e issuer settings. Production requires explicit confirmation.
pub async fn save_settings(
    firm: &Firm,
    actor: &User,
    input: UpdateNfseSettingsInput,
) -> laravel::Result<FirmNfseSettings> {
    if !FirmPolicy::manage_site_identity(actor, firm).await {
        return Err(laravel::abort_with(
            403,
            "Apenas administradores do escritório podem alterar as configurações de emissão de NFS-e.",
        ));
    }
    let validated = validate_settings_input(input)?;
    let existing = get_settings(firm.id).await?;
    let (prod_at, prod_by) = resolve_production_gate(&existing, &validated, actor.id)?;
    upsert_settings(firm.id, &validated, prod_at, prod_by).await?;
    record_activity(
        Some(firm.id),
        Some(actor.id),
        "finance.nfse.settings_updated",
        Some("Firm"),
        Some(firm.id),
        json!({ "enabled": validated.enabled, "environment": validated.environment }),
    )
    .await?;
    get_settings(firm.id).await
}

struct ValidatedSettings {
    enabled: bool,
    environment: String,
    confirm_production: bool,
    cnpj: Option<String>,
    municipal_registration: Option<String>,
    municipality_ibge: Option<String>,
    municipality_convenio: String,
    formerly_simples_migrated: bool,
    op_simp_nac: Option<String>,
    reg_ap_trib_sn: Option<String>,
    reg_esp_trib: String,
    national_service_code: Option<String>,
    municipal_service_code: Option<String>,
    nbs_code: Option<String>,
    iss_rate_bps: Option<i32>,
    dps_series: Option<String>,
}

fn validate_settings_input(input: UpdateNfseSettingsInput) -> laravel::Result<ValidatedSettings> {
    if !matches!(input.environment.as_str(), "homologacao" | "producao") {
        return Err(invalid("environment", "Selecione Homologação ou Produção."));
    }
    if !matches!(
        input.municipality_convenio.as_str(),
        "desconhecido" | "emissor_nacional" | "emissor_proprio"
    ) {
        return Err(invalid("municipality_convenio", "Convênio municipal inválido."));
    }
    let cnpj = parse_optional_cnpj(input.cnpj.as_deref())?;
    let municipality_ibge = parse_optional_ibge(input.municipality_ibge.as_deref())?;
    let (op_simp_nac, reg_ap_trib_sn, reg_esp_trib) = validate_regime(&input)?;
    let (national_service_code, nbs_code, dps_series) = validate_codes(&input)?;
    if let Some(bps) = input.iss_rate_bps
        && !(0..=1000).contains(&bps)
    {
        return Err(invalid("iss_rate_bps", "Informe uma alíquota de ISS entre 0% e 10%."));
    }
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
        iss_rate_bps: input.iss_rate_bps,
        dps_series,
    })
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
    let Some(code) = raw_reg_ap.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if !matches!(code, "1" | "2" | "3") {
        return Err(invalid(
            "reg_ap_trib_sn",
            "Regime de apuração do Simples Nacional inválido.",
        ));
    }
    // Anexo I rule E0175: Simples Nacional paying ISS inside DAS (regApTribSN = 1) must have regEspTrib = 0.
    if code == "1" && reg_esp_trib != "0" {
        return Err(invalid(
            "reg_esp_trib",
            "Na apuração integral pelo Simples Nacional (DAS), o regime especial deve ser 'Nenhum' (regra E0175).",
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

fn resolve_production_gate(
    existing: &FirmNfseSettings,
    validated: &ValidatedSettings,
    actor_id: i64,
) -> laravel::Result<(Option<laravel::time::Timestamp>, Option<i64>)> {
    if validated.environment != "producao" {
        return Ok((None, None));
    }
    if existing.environment == "producao" && existing.production_confirmed_at.is_some() {
        return Ok((Some(laravel::now().timestamp()), Some(actor_id)));
    }
    if !validated.confirm_production {
        return Err(invalid(
            "confirm_production",
            "Confirme explicitamente a ativação do ambiente de Produção antes de emitir NFS-e com validade jurídica.",
        ));
    }
    Ok((Some(laravel::now().timestamp()), Some(actor_id)))
}

async fn upsert_settings(
    firm_id: i64,
    v: &ValidatedSettings,
    prod_at: Option<laravel::time::Timestamp>,
    prod_by: Option<i64>,
) -> laravel::Result<()> {
    let exists = db::query!("SELECT 1 FROM firm_nfse_settings WHERE firm_id = {firm_id}")
        .scalar::<i32>()
        .await?
        .is_some();
    if exists {
        update_existing_settings(firm_id, v, prod_at, prod_by).await
    } else {
        insert_new_settings(firm_id, v, prod_at, prod_by).await
    }
}

async fn insert_new_settings(
    firm_id: i64,
    v: &ValidatedSettings,
    prod_at: Option<laravel::time::Timestamp>,
    prod_by: Option<i64>,
) -> laravel::Result<()> {
    db::query!(
        "INSERT INTO firm_nfse_settings (
            firm_id, enabled, environment, production_confirmed_at, production_confirmed_by,
            cnpj, municipal_registration, municipality_ibge, municipality_convenio,
            formerly_simples_migrated, op_simp_nac, reg_ap_trib_sn, reg_esp_trib,
            national_service_code, municipal_service_code, nbs_code, iss_rate_bps, dps_series,
            created_at, updated_at
        ) VALUES (
            {firm_id}, {v.enabled}, {v.environment}, {prod_at}, {prod_by},
            {v.cnpj}, {v.municipal_registration}, {v.municipality_ibge}, {v.municipality_convenio},
            {v.formerly_simples_migrated}, {v.op_simp_nac}, {v.reg_ap_trib_sn}, {v.reg_esp_trib},
            {v.national_service_code}, {v.municipal_service_code}, {v.nbs_code}, {v.iss_rate_bps},
            {v.dps_series}, NOW(), NOW()
        )"
    )
    .insert()
    .await?;
    Ok(())
}

async fn update_existing_settings(
    firm_id: i64,
    v: &ValidatedSettings,
    prod_at: Option<laravel::time::Timestamp>,
    prod_by: Option<i64>,
) -> laravel::Result<()> {
    db::query!(
        "UPDATE firm_nfse_settings SET
            enabled = {v.enabled}, environment = {v.environment},
            production_confirmed_at = COALESCE(production_confirmed_at, {prod_at}),
            production_confirmed_by = COALESCE(production_confirmed_by, {prod_by}),
            cnpj = {v.cnpj}, municipal_registration = {v.municipal_registration},
            municipality_ibge = {v.municipality_ibge}, municipality_convenio = {v.municipality_convenio},
            formerly_simples_migrated = {v.formerly_simples_migrated}, op_simp_nac = {v.op_simp_nac},
            reg_ap_trib_sn = {v.reg_ap_trib_sn}, reg_esp_trib = {v.reg_esp_trib},
            national_service_code = {v.national_service_code},
            municipal_service_code = {v.municipal_service_code}, nbs_code = {v.nbs_code},
            iss_rate_bps = {v.iss_rate_bps}, dps_series = {v.dps_series}, updated_at = NOW()
         WHERE firm_id = {firm_id}"
    )
    .update()
    .await?;
    Ok(())
}

fn clean_opt(raw: Option<&str>, max_chars: usize) -> Option<String> {
    raw.map(str::trim)
        .filter(|v| !v.is_empty())
        .map(|v| v.chars().take(max_chars).collect())
}

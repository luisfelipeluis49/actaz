//! Firm NFS-e issuer settings with no hardcoded municipal/regime/code defaults (#439, ADR 0086).

use laravel::db::{self, Transaction};
use serde::Serialize;
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::{Firm, FirmPolicy, User, record_activity};
use crate::support::br_documents::parse_cnpj;

use super::routing::{MunicipalityConvenio, ProviderRoute, ProviderRoutingInput, resolve_provider};
use super::settings_store::{
    insert_new_settings_tx, load_settings_row, lock_existing_settings_tx, update_existing_settings_tx,
};
use super::xml::IbsCbsClassification;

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
    pub ibscbs_c_ind_op: Option<String>,
    pub ibscbs_cst: Option<String>,
    pub ibscbs_c_class_trib: Option<String>,
    pub iss_rate_bps: Option<i32>,
    pub dps_series: Option<String>,
    pub next_dps_number: i64,
    pub revision: i64,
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
            ibscbs_c_ind_op: None,
            ibscbs_cst: None,
            ibscbs_c_class_trib: None,
            iss_rate_bps: None,
            dps_series: None,
            next_dps_number: 1,
            revision: 0,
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

    pub fn ibscbs_classification(&self) -> Option<IbsCbsClassification> {
        let c_ind_op = self.ibscbs_c_ind_op.as_deref().filter(|v| v.len() == 6)?;
        let cst = self.ibscbs_cst.as_deref().filter(|v| v.len() == 3)?;
        let c_class_trib = self.ibscbs_c_class_trib.as_deref().filter(|v| v.len() == 6)?;
        Some(IbsCbsClassification {
            c_ind_op: c_ind_op.to_owned(),
            cst: cst.to_owned(),
            c_class_trib: c_class_trib.to_owned(),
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
    pub ibscbs_c_ind_op: Option<String>,
    pub ibscbs_cst: Option<String>,
    pub ibscbs_c_class_trib: Option<String>,
    pub iss_rate_bps: Option<i32>,
    pub dps_series: Option<String>,
    pub next_dps_number: Option<i64>,
}

pub async fn get_settings(firm_id: i64) -> laravel::Result<FirmNfseSettings> {
    let row = load_settings_row(firm_id).await?;
    Ok(row.unwrap_or_else(|| FirmNfseSettings::empty_for(firm_id)))
}

/// Administrator-only update of NFS-e issuer settings.
/// Production activation always requires fresh explicit confirmation (M4); `next_dps_number` moves upward only (M6).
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
    let seq_audit = db::transaction(async |tx| persist_settings_tx(tx, firm.id, actor.id, &validated).await).await?;
    record_settings_audits(firm.id, actor.id, &validated, seq_audit).await?;
    get_settings(firm.id).await
}

struct SequenceAdjustmentAudit {
    previous_series: Option<String>,
    new_series: Option<String>,
    previous_next_number: i64,
    new_next_number: i64,
}

async fn persist_settings_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_id: i64,
    v: &ValidatedSettings,
) -> laravel::Result<Option<SequenceAdjustmentAudit>> {
    let existing = lock_existing_settings_tx(tx, firm_id).await?;
    let current = existing.clone().unwrap_or_else(|| FirmNfseSettings::empty_for(firm_id));
    let (prod_at, prod_by) = resolve_production_gate(&current, v, actor_id)?;
    let (resolved_next, seq_audit) = resolve_sequence_adjustment(&current, existing.is_some(), v)?;
    if existing.is_some() {
        update_existing_settings_tx(tx, firm_id, v, resolved_next, prod_at, prod_by).await?;
    } else {
        insert_new_settings_tx(tx, firm_id, v, resolved_next, prod_at, prod_by).await?;
    }
    Ok(seq_audit)
}

async fn record_settings_audits(
    firm_id: i64,
    actor_id: i64,
    v: &ValidatedSettings,
    seq_audit: Option<SequenceAdjustmentAudit>,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.settings_updated",
        Some("Firm"),
        Some(firm_id),
        json!({ "enabled": v.enabled, "environment": v.environment }),
    )
    .await?;
    if let Some(adj) = seq_audit {
        record_activity(
            Some(firm_id),
            Some(actor_id),
            "finance.nfse.sequence_adjusted",
            Some("Firm"),
            Some(firm_id),
            json!({
                "previous_series": adj.previous_series,
                "new_series": adj.new_series,
                "previous_next_number": adj.previous_next_number,
                "new_next_number": adj.new_next_number
            }),
        )
        .await?;
    }
    Ok(())
}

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
    pub dps_series: Option<String>,
    pub next_dps_number: Option<i64>,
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

fn validate_settings_input(input: UpdateNfseSettingsInput) -> laravel::Result<ValidatedSettings> {
    validate_env_and_convenio(&input.environment, &input.municipality_convenio)?;
    let cnpj = parse_optional_cnpj(input.cnpj.as_deref())?;
    let municipality_ibge = parse_optional_ibge(input.municipality_ibge.as_deref())?;
    let (op_simp_nac, reg_ap_trib_sn, reg_esp_trib) = validate_regime(&input)?;
    let (national_service_code, nbs_code, dps_series) = validate_codes(&input)?;
    let (ibscbs_c_ind_op, ibscbs_cst, ibscbs_c_class_trib) = validate_ibscbs(&input)?;
    validate_iss_and_sequence(input.iss_rate_bps, input.next_dps_number)?;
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
    let Some(code) = raw_reg_ap.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if !matches!(code, "1" | "2" | "3") {
        return Err(invalid(
            "reg_ap_trib_sn",
            "Regime de apuração do Simples Nacional inválido.",
        ));
    }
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

/// Production requires fresh explicit confirmation on EVERY activation: switching from `homologacao`
/// to `producao`, or re-enabling issuance while in `producao` (M4).
fn resolve_production_gate(
    existing: &FirmNfseSettings,
    validated: &ValidatedSettings,
    actor_id: i64,
) -> laravel::Result<(Option<laravel::time::Timestamp>, Option<i64>)> {
    if validated.environment != "producao" {
        return Ok((None, None));
    }
    let already_active_prod = existing.environment == "producao"
        && existing.production_confirmed_at.is_some()
        && (existing.enabled || !validated.enabled);
    if already_active_prod {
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

/// Allows an administrator to advance `next_dps_number` upward only (or switch series) with audit trail (M6).
fn resolve_sequence_adjustment(
    existing: &FirmNfseSettings,
    has_existing_row: bool,
    v: &ValidatedSettings,
) -> laravel::Result<(i64, Option<SequenceAdjustmentAudit>)> {
    let series_changed = existing.dps_series != v.dps_series;
    let target = v.next_dps_number.unwrap_or(existing.next_dps_number);
    if !series_changed && target < existing.next_dps_number {
        return Err(invalid(
            "next_dps_number",
            "O próximo número da DPS/RPS só pode ser ajustado para cima na mesma série para evitar colisões.",
        ));
    }
    let changed = has_existing_row && (series_changed || target != existing.next_dps_number);
    let audit = changed.then(|| SequenceAdjustmentAudit {
        previous_series: existing.dps_series.clone(),
        new_series: v.dps_series.clone(),
        previous_next_number: existing.next_dps_number,
        new_next_number: target,
    });
    Ok((target, audit))
}

fn clean_opt(raw: Option<&str>, max_chars: usize) -> Option<String> {
    raw.map(str::trim)
        .filter(|v| !v.is_empty())
        .map(|v| v.chars().take(max_chars).collect())
}

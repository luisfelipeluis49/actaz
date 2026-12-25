//! Firm NFS-e issuer settings with no hardcoded municipal/regime/code defaults (#439, ADR 0086).

use laravel::db::{self, Transaction};
use serde::Serialize;

use crate::models::deadline_workflow::invalid;
use crate::models::{Firm, FirmPolicy, User};

use super::contract::SettingsIssue;
use super::fixed_iss::{FixedIssForm, FixedIssRecord, forget_answers_tx};
use super::routing::{MunicipalityConvenio, ProviderRoute, ProviderRoutingInput, resolve_provider};
use super::settings_store::{
    ProductionGate, SequenceAdjustmentAudit, SettingsAudit, insert_new_settings_tx, load_settings_tx,
    lock_existing_settings_tx, max_used_dps_number_tx, record_settings_audits, update_existing_settings_tx,
};
use super::settings_validation::{ValidatedSettings, validate_settings_input};
use super::tax_rules::{TaxRules, TaxRulesInput, resolve_reduction, store_tax_rules_tx, tax_changes};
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
    /// The rate of the city, kept once for the firm (`invoicing::save_iss_settings`).
    pub iss_rate_bps: Option<i32>,
    pub rps_taxation: Option<String>,
    #[db(json)]
    #[serde(flatten)]
    pub tax_rules: TaxRules,
    #[db(json)]
    #[serde(flatten)]
    pub fixed_iss: FixedIssRecord,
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
            rps_taxation: None,
            tax_rules: TaxRules::default(),
            fixed_iss: FixedIssRecord::default(),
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

    pub fn municipal_tax(&self) -> MunicipalTaxSettings {
        MunicipalTaxSettings {
            rps_taxation: self.rps_taxation.clone(),
            fixed_iss_form: None,
        }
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

/// Tax settings used only by city layouts. They travel as one value, so a city with another field adds it
/// here and not in the shared issuance code.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MunicipalTaxSettings {
    /// Taxation letter of the RPS (`T` = taxed in the city).
    pub rps_taxation: Option<String>,
    /// How to write the rate of a firm with a fixed ISS. `None` for every other firm.
    pub fixed_iss_form: Option<FixedIssForm>,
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
    pub rps_taxation: Option<String>,
    pub tax_rules: TaxRulesInput,
    pub dps_series: Option<String>,
    pub next_dps_number: Option<i64>,
}

pub async fn get_settings(firm_id: i64) -> laravel::Result<FirmNfseSettings> {
    db::transaction(async |tx| load_settings_tx(tx, firm_id).await).await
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
    ensure_provider_accepts(firm.id, &validated).await?;
    let audit = db::transaction(async |tx| persist_settings_tx(tx, firm.id, actor.id, &validated).await).await?;
    record_settings_audits(firm.id, actor.id, &validated, audit).await?;
    get_settings(firm.id).await
}

/// The provider that will issue for these settings refuses values its layout cannot carry.
async fn ensure_provider_accepts(firm_id: i64, validated: &ValidatedSettings) -> laravel::Result<()> {
    let mut settings = validated.as_settings(firm_id);
    settings.iss_rate_bps = get_settings(firm_id).await?.iss_rate_bps;
    match provider_issues(&settings).await?.into_iter().next() {
        Some(issue) => Err(invalid(issue.field, &issue.message)),
        None => Ok(()),
    }
}

/// What the firm's provider says against an ISS rate that is about to be saved.
pub(crate) async fn iss_rate_refusal(firm_id: i64, rate_bps: i32) -> laravel::Result<Option<String>> {
    let mut settings = get_settings(firm_id).await?;
    settings.iss_rate_bps = Some(rate_bps);
    let issues = provider_issues(&settings).await?;
    let about_the_rate = issues.into_iter().find(|issue| issue.field == "iss_rate_percent");
    Ok(about_the_rate.map(|issue| issue.message))
}

async fn provider_issues(settings: &FirmNfseSettings) -> laravel::Result<Vec<SettingsIssue>> {
    let firm_id = settings.firm_id;
    let legal_form = db::query!("SELECT legal_form FROM firms WHERE id = {firm_id}")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let route = settings.resolve_route(&legal_form, super::SAO_PAULO_PROVIDER_AVAILABLE);
    let provider = route
        .provider()
        .and_then(|kind| super::resolve_provider_instance(firm_id, kind));
    Ok(provider.map_or_else(Vec::new, |provider| provider.settings_issues(settings)))
}

async fn persist_settings_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_id: i64,
    v: &ValidatedSettings,
) -> laravel::Result<SettingsAudit> {
    let existing = lock_existing_settings_tx(tx, firm_id).await?;
    let current = existing.clone().unwrap_or_else(|| FirmNfseSettings::empty_for(firm_id));
    let prod_gate = resolve_production_gate(&current, v, actor_id)?;
    let codes = (v.ibscbs_cst.as_deref(), v.ibscbs_c_class_trib.as_deref());
    let reduction = resolve_reduction(&current, codes, v.confirm_ibscbs_reduction)?;
    let max_used = max_used_dps_number_tx(tx, firm_id, v.dps_series.as_deref()).await?;
    let (resolved_next, sequence) = resolve_sequence_adjustment(&current, existing.is_some(), v, max_used)?;
    if existing.is_some() {
        update_existing_settings_tx(tx, firm_id, v, resolved_next, prod_gate).await?;
        if another_issuer_or_service(&current, v) {
            forget_answers_tx(tx, firm_id).await?;
        }
    } else {
        insert_new_settings_tx(tx, firm_id, v, resolved_next, prod_gate).await?;
    }
    store_tax_rules_tx(tx, firm_id, actor_id, &v.tax_rules, reduction).await?;
    Ok(SettingsAudit {
        sequence,
        tax_changes: tax_changes(&current, &v.as_settings(firm_id)),
        reduction,
    })
}

fn another_issuer_or_service(current: &FirmNfseSettings, v: &ValidatedSettings) -> bool {
    current.cnpj != v.cnpj
        || current.municipal_registration != v.municipal_registration
        || current.municipal_service_code != v.municipal_service_code
}

/// Production requires fresh explicit confirmation on EVERY activation: switching from `homologacao`
/// to `producao`, or re-enabling issuance while in `producao` (M4). Re-saving settings while already
/// active in `producao` preserves the original `production_confirmed_at` and `production_confirmed_by` (#11).
fn resolve_production_gate(
    existing: &FirmNfseSettings,
    validated: &ValidatedSettings,
    actor_id: i64,
) -> laravel::Result<ProductionGate> {
    if validated.environment != "producao" {
        return Ok(ProductionGate::Clear);
    }
    let already_active_prod = existing.environment == "producao"
        && existing.production_confirmed_at.is_some()
        && (existing.enabled || !validated.enabled);
    if already_active_prod {
        return Ok(ProductionGate::PreserveExisting);
    }
    if !validated.confirm_production {
        return Err(invalid(
            "confirm_production",
            "Confirme explicitamente a ativação do ambiente de Produção antes de emitir NFS-e com validade jurídica.",
        ));
    }
    Ok(ProductionGate::RecordNew(laravel::now().timestamp(), actor_id))
}

/// Allows an administrator to advance `next_dps_number` upward only (or switch series) with audit
/// trail (M6), comparing against the highest number ever used in `series` across BOTH environments (F2).
fn resolve_sequence_adjustment(
    existing: &FirmNfseSettings,
    has_existing_row: bool,
    v: &ValidatedSettings,
    max_used_in_series: i64,
) -> laravel::Result<(i64, Option<SequenceAdjustmentAudit>)> {
    let series_changed = existing.dps_series != v.dps_series;
    let target = v.next_dps_number.unwrap_or(existing.next_dps_number);
    if !series_changed && target < existing.next_dps_number {
        return Err(invalid(
            "next_dps_number",
            "O próximo número da DPS/RPS só pode ser ajustado para cima na mesma série para evitar colisões.",
        ));
    }
    if target <= max_used_in_series {
        return Err(invalid(
            "next_dps_number",
            &format!(
                "Esta série já utilizou até o número {max_used_in_series} (considerando Homologação e Produção, pois o identificador DPS é único entre ambientes). Informe um próximo número igual ou superior a {}.",
                max_used_in_series + 1
            ),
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

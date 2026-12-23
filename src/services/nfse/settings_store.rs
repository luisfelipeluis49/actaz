//! Database persistence for `firm_nfse_settings` with atomic sequence locking (#439, ADR 0086).

use laravel::db::{self, Transaction};
use serde_json::{Value, json};

use crate::models::record_activity;

use super::settings::FirmNfseSettings;
use super::settings_validation::ValidatedSettings;
use super::tax_rules::ReductionConfirmation;

pub(super) enum ProductionGate {
    Clear,
    PreserveExisting,
    RecordNew(laravel::time::Timestamp, i64),
}

pub(super) struct SequenceAdjustmentAudit {
    pub previous_series: Option<String>,
    pub new_series: Option<String>,
    pub previous_next_number: i64,
    pub new_next_number: i64,
}

/// What the activity log keeps about one save.
pub(super) struct SettingsAudit {
    pub sequence: Option<SequenceAdjustmentAudit>,
    pub tax_changes: Value,
    pub reduction: ReductionConfirmation,
}

pub(super) async fn load_settings_row(firm_id: i64) -> laravel::Result<Option<FirmNfseSettings>> {
    db::query!(
        "SELECT firm_id, enabled, environment, production_confirmed_at::text AS production_confirmed_at,
                cnpj, municipal_registration, municipality_ibge, municipality_convenio,
                formerly_simples_migrated, op_simp_nac, reg_ap_trib_sn, reg_esp_trib,
                national_service_code, municipal_service_code, nbs_code,
                ibscbs_c_ind_op, ibscbs_cst, ibscbs_c_class_trib,
                iss_rate_bps, rps_taxation, own_pis_rate_bps, own_cofins_rate_bps,
                jsonb_build_object(
                    'reg_ap_ibscbs_sn', reg_ap_ibscbs_sn, 'own_tax_base', own_tax_base,
                    'ibscbs_reduction_confirmed_at', ibscbs_reduction_confirmed_at::text,
                    'simples_effective_rate_bps', simples_effective_rate_bps,
                    'simples_effective_rate_month', simples_effective_rate_month,
                    'approx_federal_bps', approx_federal_bps, 'approx_state_bps', approx_state_bps,
                    'approx_city_bps', approx_city_bps, 'approx_source', approx_source,
                    'approx_source_date', approx_source_date::text) AS tax_rules,
                dps_series, next_dps_number, revision
         FROM firm_nfse_settings WHERE firm_id = {firm_id}"
    )
    .select_one_as::<FirmNfseSettings>()
    .await
}

pub(super) async fn lock_existing_settings_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
) -> laravel::Result<Option<FirmNfseSettings>> {
    tx.query(
        "SELECT firm_id, enabled, environment, production_confirmed_at::text AS production_confirmed_at,
                cnpj, municipal_registration, municipality_ibge, municipality_convenio,
                formerly_simples_migrated, op_simp_nac, reg_ap_trib_sn, reg_esp_trib,
                national_service_code, municipal_service_code, nbs_code,
                ibscbs_c_ind_op, ibscbs_cst, ibscbs_c_class_trib,
                iss_rate_bps, rps_taxation, own_pis_rate_bps, own_cofins_rate_bps,
                jsonb_build_object(
                    'reg_ap_ibscbs_sn', reg_ap_ibscbs_sn, 'own_tax_base', own_tax_base,
                    'ibscbs_reduction_confirmed_at', ibscbs_reduction_confirmed_at::text,
                    'simples_effective_rate_bps', simples_effective_rate_bps,
                    'simples_effective_rate_month', simples_effective_rate_month,
                    'approx_federal_bps', approx_federal_bps, 'approx_state_bps', approx_state_bps,
                    'approx_city_bps', approx_city_bps, 'approx_source', approx_source,
                    'approx_source_date', approx_source_date::text) AS tax_rules,
                dps_series, next_dps_number, revision
         FROM firm_nfse_settings WHERE firm_id = $1 FOR UPDATE",
    )
    .bind(firm_id)
    .select_one_as::<FirmNfseSettings>()
    .await
}

const INSERT_SETTINGS_SQL: &str = "INSERT INTO firm_nfse_settings (
    firm_id, enabled, environment, production_confirmed_at, production_confirmed_by,
    cnpj, municipal_registration, municipality_ibge, municipality_convenio,
    formerly_simples_migrated, op_simp_nac, reg_ap_trib_sn, reg_esp_trib,
    national_service_code, municipal_service_code, nbs_code,
    ibscbs_c_ind_op, ibscbs_cst, ibscbs_c_class_trib,
    iss_rate_bps, dps_series, next_dps_number, rps_taxation, own_pis_rate_bps, own_cofins_rate_bps,
    revision, created_at, updated_at
) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24,$25,1,NOW(),NOW())";

const UPDATE_SETTINGS_SQL: &str = "UPDATE firm_nfse_settings
 SET enabled = $1, environment = $2,
     production_confirmed_at = CASE WHEN $23 THEN production_confirmed_at ELSE $3 END,
     production_confirmed_by = CASE WHEN $23 THEN production_confirmed_by ELSE $4 END,
     cnpj = $5, municipal_registration = $6, municipality_ibge = $7, municipality_convenio = $8,
     formerly_simples_migrated = $9, op_simp_nac = $10, reg_ap_trib_sn = $11, reg_esp_trib = $12,
     national_service_code = $13, municipal_service_code = $14, nbs_code = $15,
     ibscbs_c_ind_op = $16, ibscbs_cst = $17, ibscbs_c_class_trib = $18,
     iss_rate_bps = $19, dps_series = $20, next_dps_number = $21,
     rps_taxation = $24, own_pis_rate_bps = $25, own_cofins_rate_bps = $26,
     revision = revision + 1, updated_at = NOW()
 WHERE firm_id = $22";

fn unpack_production_gate(gate: ProductionGate) -> (bool, Option<laravel::time::Timestamp>, Option<i64>) {
    match gate {
        ProductionGate::Clear => (false, None, None),
        ProductionGate::PreserveExisting => (true, None, None),
        ProductionGate::RecordNew(at, by) => (false, Some(at), Some(by)),
    }
}

pub(super) async fn insert_new_settings_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    v: &ValidatedSettings,
    next_dps_number: i64,
    gate: ProductionGate,
) -> laravel::Result<()> {
    let (_, prod_at, prod_by) = unpack_production_gate(gate);
    tx.query(INSERT_SETTINGS_SQL)
        .bind(firm_id)
        .bind(v.enabled)
        .bind(&v.environment)
        .bind(prod_at)
        .bind(prod_by)
        .bind(v.cnpj.as_deref())
        .bind(v.municipal_registration.as_deref())
        .bind(v.municipality_ibge.as_deref())
        .bind(&v.municipality_convenio)
        .bind(v.formerly_simples_migrated)
        .bind(v.op_simp_nac.as_deref())
        .bind(v.reg_ap_trib_sn.as_deref())
        .bind(&v.reg_esp_trib)
        .bind(v.national_service_code.as_deref())
        .bind(v.municipal_service_code.as_deref())
        .bind(v.nbs_code.as_deref())
        .bind(v.ibscbs_c_ind_op.as_deref())
        .bind(v.ibscbs_cst.as_deref())
        .bind(v.ibscbs_c_class_trib.as_deref())
        .bind(v.iss_rate_bps)
        .bind(v.dps_series.as_deref())
        .bind(next_dps_number)
        .bind(v.rps_taxation.as_deref())
        .bind(v.own_pis_rate_bps)
        .bind(v.own_cofins_rate_bps)
        .insert()
        .await?;
    Ok(())
}

pub(super) async fn update_existing_settings_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    v: &ValidatedSettings,
    next_dps_number: i64,
    gate: ProductionGate,
) -> laravel::Result<()> {
    let (preserve, prod_at, prod_by) = unpack_production_gate(gate);
    tx.query(UPDATE_SETTINGS_SQL)
        .bind(v.enabled)
        .bind(&v.environment)
        .bind(prod_at)
        .bind(prod_by)
        .bind(v.cnpj.as_deref())
        .bind(v.municipal_registration.as_deref())
        .bind(v.municipality_ibge.as_deref())
        .bind(&v.municipality_convenio)
        .bind(v.formerly_simples_migrated)
        .bind(v.op_simp_nac.as_deref())
        .bind(v.reg_ap_trib_sn.as_deref())
        .bind(&v.reg_esp_trib)
        .bind(v.national_service_code.as_deref())
        .bind(v.municipal_service_code.as_deref())
        .bind(v.nbs_code.as_deref())
        .bind(v.ibscbs_c_ind_op.as_deref())
        .bind(v.ibscbs_cst.as_deref())
        .bind(v.ibscbs_c_class_trib.as_deref())
        .bind(v.iss_rate_bps)
        .bind(v.dps_series.as_deref())
        .bind(next_dps_number)
        .bind(firm_id)
        .bind(preserve)
        .bind(v.rps_taxation.as_deref())
        .bind(v.own_pis_rate_bps)
        .bind(v.own_cofins_rate_bps)
        .update()
        .await?;
    Ok(())
}

pub(super) async fn max_used_dps_number_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    series: Option<&str>,
) -> laravel::Result<i64> {
    let Some(series) = series else {
        return Ok(0);
    };
    let max = tx
        .query(
            "SELECT COALESCE(MAX(dps_number), 0)::bigint FROM nfse_documents
             WHERE firm_id = $1 AND dps_series = $2",
        )
        .bind(firm_id)
        .bind(series)
        .scalar::<i64>()
        .await?;
    Ok(max.unwrap_or(0))
}

pub(super) async fn record_settings_audits(
    firm_id: i64,
    actor_id: i64,
    v: &ValidatedSettings,
    audit: SettingsAudit,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.settings_updated",
        Some("Firm"),
        Some(firm_id),
        json!({
            "enabled": v.enabled,
            "environment": v.environment,
            "tax_changes": audit.tax_changes,
            "ibscbs_reduction_confirmed": audit.reduction == ReductionConfirmation::Record,
        }),
    )
    .await?;
    if let Some(adj) = audit.sequence {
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

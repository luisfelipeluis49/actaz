use laravel::db::{self, FromRow, Transaction};
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::json;

use super::calc;
use super::{REGIME_MANUAL, REGIME_PRESUMIDO, REGIME_SIMPLES, SUBJECT_PROFILE, cents_str, invalid, opt_cents_str};
use crate::models::record_activity;

#[derive(Clone, Debug, Serialize)]
pub struct FirmFiscal {
    pub legal_form: String,
    pub tax_regime: String,
    pub revenue_recognition: String,
    /// `None` when the module does not apply (autonomous lawyer, Carnê-Leão).
    pub regime: Option<&'static str>,
    /// ISS answers of the firm, typed on the invoicing page (or `reg_esp_trib = 6` in NFS-e settings).
    pub iss_fixo: bool,
    pub iss_rate_bps: Option<i32>,
    /// How a Simples Nacional firm collects IBS and CBS from 2027 (`1`, `2`, or `3`), from NFS-e settings.
    pub reg_ap_ibscbs_sn: Option<String>,
    /// Stored 30% CBS/IBS reduction answer from NFS-e settings: `reduzida_30`, `reduzida_pendente`, `cheia`, or `None`.
    pub ibscbs_reduction: Option<String>,
}

#[derive(FromRow)]
struct FirmFiscalRow {
    legal_form: String,
    tax_regime: String,
    revenue_recognition: String,
    iss_fixo: bool,
    iss_rate_bps: Option<i32>,
    reg_ap_ibscbs_sn: Option<String>,
    ibscbs_c_ind_op: Option<String>,
    ibscbs_cst: Option<String>,
    ibscbs_c_class_trib: Option<String>,
    ibscbs_reduction_confirmed: bool,
}

pub async fn firm_fiscal(firm_id: i64) -> laravel::Result<FirmFiscal> {
    let row = db::query!(
        "SELECT f.legal_form, f.tax_regime, f.revenue_recognition,
            (f.iss_fixo OR COALESCE(s.reg_esp_trib, '0') = '6') AS iss_fixo,
            f.iss_rate_bps, s.reg_ap_ibscbs_sn, s.ibscbs_c_ind_op, s.ibscbs_cst, s.ibscbs_c_class_trib,
            (s.ibscbs_reduction_confirmed_at IS NOT NULL) AS ibscbs_reduction_confirmed
         FROM firms f LEFT JOIN firm_nfse_settings s ON s.firm_id = f.id
         WHERE f.id = {firm_id}"
    )
    .select_one_as::<FirmFiscalRow>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let regime = resolve_regime(&row.legal_form, &row.tax_regime);
    let ibscbs_reduction = classify_ibscbs_reduction(&row).map(str::to_owned);
    Ok(FirmFiscal {
        legal_form: row.legal_form,
        tax_regime: row.tax_regime,
        revenue_recognition: row.revenue_recognition,
        regime,
        iss_fixo: row.iss_fixo,
        iss_rate_bps: row.iss_rate_bps,
        reg_ap_ibscbs_sn: row.reg_ap_ibscbs_sn,
        ibscbs_reduction,
    })
}

fn resolve_regime(legal_form: &str, tax_regime: &str) -> Option<&'static str> {
    if legal_form == "autonomo_pf" {
        return None;
    }
    match tax_regime {
        "simples_nacional" => Some(REGIME_SIMPLES),
        "lucro_presumido" => Some(REGIME_PRESUMIDO),
        "lucro_real" => Some(REGIME_MANUAL),
        _ => None,
    }
}

fn classify_ibscbs_reduction(row: &FirmFiscalRow) -> Option<&'static str> {
    let valid_op = row.ibscbs_c_ind_op.as_deref().is_some_and(|v| v.len() == 6);
    if !valid_op {
        return None;
    }
    match (row.ibscbs_cst.as_deref(), row.ibscbs_c_class_trib.as_deref()) {
        (Some("200"), Some("200052")) if row.ibscbs_reduction_confirmed => Some("reduzida_30"),
        (Some("200"), Some("200052")) => Some("reduzida_pendente"),
        (Some("000"), Some("000001")) => Some("cheia"),
        _ => None,
    }
}

#[derive(Clone, Debug, Serialize, FromRow)]
pub struct TaxProfile {
    pub revision: i64,
    pub simples_annex: String,
    #[serde(with = "opt_cents_str")]
    pub rbt12_override_cents: Option<i64>,
    pub rbt12_override_month: Option<String>,
    #[serde(with = "cents_str")]
    pub iss_fixed_per_professional_cents: i64,
    pub iss_professionals_count: i32,
    pub presumption_bps: i32,
    pub irpj_bps: i32,
    pub irpj_additional_bps: i32,
    #[serde(with = "cents_str")]
    pub irpj_additional_threshold_cents: i64,
    pub csll_bps: i32,
    pub das_due_day: i16,
    pub darf_due_day: i16,
    pub iss_due_day: i16,
    pub updated_at: String,
}

/// The firm's profile. The row is created with the firm; this repairs a missing one instead of failing.
pub async fn profile(firm_id: i64) -> laravel::Result<TaxProfile> {
    db::query!("INSERT INTO firm_tax_profiles (firm_id) VALUES ({firm_id}) ON CONFLICT (firm_id) DO NOTHING")
        .statement()
        .await?;
    db::query!(
        "SELECT revision, simples_annex, rbt12_override_cents, rbt12_override_month::text AS rbt12_override_month,
            iss_fixed_per_professional_cents, iss_professionals_count, presumption_bps, irpj_bps, irpj_additional_bps,
            irpj_additional_threshold_cents, csll_bps, das_due_day, darf_due_day, iss_due_day,
            updated_at::text AS updated_at
         FROM firm_tax_profiles WHERE firm_id = {firm_id}"
    )
    .select_as::<TaxProfile>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))
}

#[derive(Clone, Debug)]
pub struct ProfileUpdate {
    pub simples_annex: String,
    pub rbt12_override_cents: Option<i64>,
    /// First day of the month the override applies to (`YYYY-MM-01`).
    pub rbt12_override_month: Option<String>,
    pub iss_fixed_per_professional_cents: i64,
    pub iss_professionals_count: i32,
    pub presumption_bps: i32,
    pub irpj_bps: i32,
    pub irpj_additional_bps: i32,
    pub irpj_additional_threshold_cents: i64,
    pub csll_bps: i32,
    pub das_due_day: i16,
    pub darf_due_day: i16,
    pub iss_due_day: i16,
}

fn validate_update(update: &ProfileUpdate) -> laravel::Result<()> {
    validate_simples_and_iss(update)?;
    validate_percentages(update)?;
    validate_due_days(update)?;
    validate_rbt12_override(update)
}

/// The Simples annex and the fixed ISS per professional.
fn validate_simples_and_iss(update: &ProfileUpdate) -> laravel::Result<()> {
    if calc::annex_table(&update.simples_annex).is_none() {
        return Err(invalid("simples_annex", "Selecione o anexo III, IV ou V."));
    }
    if update.iss_fixed_per_professional_cents < 0 || !(0..=1000).contains(&update.iss_professionals_count) {
        return Err(invalid(
            "iss_fixed_per_professional_brl",
            "Confira o ISS fixo e o número de profissionais.",
        ));
    }
    Ok(())
}

/// Each tax percentage must be between 0% and 100%, and the IRPJ surcharge threshold cannot be negative.
fn validate_percentages(update: &ProfileUpdate) -> laravel::Result<()> {
    for (field, bps) in [
        ("presumption_percent", update.presumption_bps),
        ("irpj_percent", update.irpj_bps),
        ("irpj_additional_percent", update.irpj_additional_bps),
        ("csll_percent", update.csll_bps),
    ] {
        if !(0..=10_000).contains(&bps) {
            return Err(invalid(field, "Informe um percentual entre 0% e 100%."));
        }
    }
    if update.irpj_additional_threshold_cents < 0 {
        return Err(invalid("irpj_additional_threshold_brl", "Informe um valor válido."));
    }
    Ok(())
}

/// The three due days of the month (DAS, DARF, ISS) must be between 1 and 31.
fn validate_due_days(update: &ProfileUpdate) -> laravel::Result<()> {
    for (field, day) in [
        ("das_due_day", update.das_due_day),
        ("darf_due_day", update.darf_due_day),
        ("iss_due_day", update.iss_due_day),
    ] {
        if !(1..=31).contains(&day) {
            return Err(invalid(field, "Informe um dia entre 1 e 31."));
        }
    }
    Ok(())
}

/// The RBT12 override needs both its value and its month, or neither.
fn validate_rbt12_override(update: &ProfileUpdate) -> laravel::Result<()> {
    match (&update.rbt12_override_cents, &update.rbt12_override_month) {
        (None, None) => {}
        (Some(cents), Some(month)) if *cents >= 0 && month.ends_with("-01") && month.parse::<Date>().is_ok() => {}
        _ => {
            return Err(invalid(
                "rbt12_override_month",
                "Informe o valor da RBT12 e o mês a que ele se aplica, ou deixe os dois em branco.",
            ));
        }
    }
    Ok(())
}

/// Saves the profile as the next revision. The row is locked first and the revision the member saw must still be the
/// current one, so two tabs never overwrite each other silently.
pub async fn save_profile(
    firm_id: i64,
    user_id: i64,
    expected_revision: i64,
    update: &ProfileUpdate,
) -> laravel::Result<i64> {
    validate_update(update)?;
    profile(firm_id).await?;
    db::transaction(async |tx| save_profile_tx(tx, firm_id, user_id, expected_revision, update).await).await
}

/// Locks the profile, checks the revision, writes the next revision and records the activity.
async fn save_profile_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    expected_revision: i64,
    update: &ProfileUpdate,
) -> laravel::Result<i64> {
    // The firm first and then the profile, as closing a month does.
    tx.query("SELECT id FROM firms WHERE id = $1 FOR KEY SHARE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?;
    let next = next_revision_tx(tx, firm_id, expected_revision).await?;
    write_profile_tx(tx, firm_id, user_id, update, next).await?;
    record_activity(
        Some(firm_id),
        Some(user_id),
        "tax.profile.updated",
        Some(SUBJECT_PROFILE),
        None,
        json!({"revision": next}),
    )
    .await?;
    Ok(next)
}

/// Locks the profile row and returns the revision that follows `expected_revision`, which must still be current.
async fn next_revision_tx(tx: &mut Transaction<'_>, firm_id: i64, expected_revision: i64) -> laravel::Result<i64> {
    let current = tx
        .query("SELECT revision FROM firm_tax_profiles WHERE firm_id = $1 FOR UPDATE")
        .bind(firm_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if current != expected_revision {
        return Err(laravel::abort_with(
            409,
            "O perfil tributário foi alterado em outra aba. Recarregue a página e tente novamente.",
        ));
    }
    Ok(current + 1)
}

/// Writes every profile field and the new revision.
const WRITE_PROFILE_SQL: &str = "UPDATE firm_tax_profiles SET simples_annex = $2, rbt12_override_cents = $3,
                rbt12_override_month = $4::date, iss_fixed_per_professional_cents = $5, iss_professionals_count = $6,
                presumption_bps = $7, irpj_bps = $8, irpj_additional_bps = $9, irpj_additional_threshold_cents = $10,
                csll_bps = $11, das_due_day = $12, darf_due_day = $13, iss_due_day = $14, revision = $15,
                updated_by_user_id = $16, updated_at = now()
             WHERE firm_id = $1";

async fn write_profile_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    update: &ProfileUpdate,
    next: i64,
) -> laravel::Result<()> {
    tx.query(WRITE_PROFILE_SQL)
        .bind(firm_id)
        .bind(&update.simples_annex)
        .bind(update.rbt12_override_cents)
        .bind(update.rbt12_override_month.as_deref())
        .bind(update.iss_fixed_per_professional_cents)
        .bind(update.iss_professionals_count)
        .bind(update.presumption_bps)
        .bind(update.irpj_bps)
        .bind(update.irpj_additional_bps)
        .bind(update.irpj_additional_threshold_cents)
        .bind(update.csll_bps)
        .bind(i32::from(update.das_due_day))
        .bind(i32::from(update.darf_due_day))
        .bind(i32::from(update.iss_due_day))
        .bind(next)
        .bind(user_id)
        .update()
        .await?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------------
// The apuração
// ---------------------------------------------------------------------------------------------------------------------

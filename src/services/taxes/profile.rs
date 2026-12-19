use laravel::db::{self, FromRow, Transaction};
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::{Map, Value, json};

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
}

pub async fn firm_fiscal(firm_id: i64) -> laravel::Result<FirmFiscal> {
    let (legal_form, tax_regime, revenue_recognition) =
        db::query!("SELECT legal_form, tax_regime, revenue_recognition FROM firms WHERE id = {firm_id}")
            .select_one_as::<(String, String, String)>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
    let regime = if legal_form == "autonomo_pf" {
        None
    } else {
        match tax_regime.as_str() {
            "simples_nacional" => Some(REGIME_SIMPLES),
            "lucro_presumido" => Some(REGIME_PRESUMIDO),
            "lucro_real" => Some(REGIME_MANUAL),
            _ => None,
        }
    };
    Ok(FirmFiscal {
        legal_form,
        tax_regime,
        revenue_recognition,
        regime,
    })
}

#[derive(Clone, Debug, Serialize, FromRow)]
pub struct TaxProfile {
    pub revision: i64,
    pub simples_annex: String,
    #[serde(with = "opt_cents_str")]
    pub rbt12_override_cents: Option<i64>,
    pub rbt12_override_month: Option<String>,
    pub iss_mode: String,
    pub iss_rate_bps: i32,
    #[serde(with = "cents_str")]
    pub iss_fixed_per_professional_cents: i64,
    pub iss_professionals_count: i32,
    pub presumption_bps: i32,
    pub irpj_bps: i32,
    pub irpj_additional_bps: i32,
    #[serde(with = "cents_str")]
    pub irpj_additional_threshold_cents: i64,
    pub csll_bps: i32,
    pub pis_bps: i32,
    pub cofins_bps: i32,
    pub das_due_day: i16,
    pub darf_due_day: i16,
    pub iss_due_day: i16,
    pub withholding_defaults: String,
    pub updated_at: String,
}

/// The firm's profile. The row is created with the firm; this repairs a missing one instead of failing.
pub async fn profile(firm_id: i64) -> laravel::Result<TaxProfile> {
    db::query!("INSERT INTO firm_tax_profiles (firm_id) VALUES ({firm_id}) ON CONFLICT (firm_id) DO NOTHING")
        .statement()
        .await?;
    db::query!(
        "SELECT revision, simples_annex, rbt12_override_cents, rbt12_override_month::text AS rbt12_override_month,
            iss_mode, iss_rate_bps, iss_fixed_per_professional_cents, iss_professionals_count, presumption_bps, irpj_bps,
            irpj_additional_bps, irpj_additional_threshold_cents, csll_bps, pis_bps, cofins_bps, das_due_day,
            darf_due_day, iss_due_day, withholding_defaults::text AS withholding_defaults, updated_at::text AS updated_at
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
    pub iss_mode: String,
    pub iss_rate_bps: i32,
    pub iss_fixed_per_professional_cents: i64,
    pub iss_professionals_count: i32,
    pub presumption_bps: i32,
    pub irpj_bps: i32,
    pub irpj_additional_bps: i32,
    pub irpj_additional_threshold_cents: i64,
    pub csll_bps: i32,
    pub pis_bps: i32,
    pub cofins_bps: i32,
    pub das_due_day: i16,
    pub darf_due_day: i16,
    pub iss_due_day: i16,
    pub withholding_defaults: Value,
}

pub const CLIENT_TYPES: [&str; 3] = ["pessoa_juridica", "pessoa_fisica", "orgao_publico"];

fn validate_update(update: &ProfileUpdate) -> laravel::Result<()> {
    validate_simples_and_iss(update)?;
    validate_percentages(update)?;
    validate_due_days(update)?;
    validate_rbt12_override(update)?;
    validate_withholding_defaults(&update.withholding_defaults)
}

/// The Simples annex, the ISS form, its rate, and the fixed ISS per professional.
fn validate_simples_and_iss(update: &ProfileUpdate) -> laravel::Result<()> {
    if calc::annex_table(&update.simples_annex).is_none() {
        return Err(invalid("simples_annex", "Selecione o anexo III, IV ou V."));
    }
    if !["aliquota", "fixo_profissional"].contains(&update.iss_mode.as_str()) {
        return Err(invalid("iss_mode", "Selecione a forma de cálculo do ISS."));
    }
    if !(0..=500).contains(&update.iss_rate_bps) {
        return Err(invalid("iss_rate_percent", "A alíquota do ISS vai de 0% a 5%."));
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
        ("pis_percent", update.pis_bps),
        ("cofins_percent", update.cofins_bps),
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

/// The withholding defaults must hold exactly one valid entry per client type.
fn validate_withholding_defaults(value: &Value) -> laravel::Result<()> {
    let defaults = value
        .as_object()
        .ok_or_else(|| invalid("withholding_defaults", "Confira as retenções padrão."))?;
    if defaults.len() != CLIENT_TYPES.len() {
        return Err(invalid("withholding_defaults", "Confira as retenções padrão."));
    }
    for client_type in CLIENT_TYPES {
        let entry = defaults
            .get(client_type)
            .and_then(Value::as_object)
            .ok_or_else(|| invalid("withholding_defaults", "Confira as retenções padrão."))?;
        if !withholding_entry_valid(entry) {
            return Err(invalid("withholding_defaults", "Confira as retenções padrão."));
        }
    }
    Ok(())
}

/// One client type's defaults: IRRF and CSRF rates in basis points (0 to 100%), and the ISS withholding flag.
fn withholding_entry_valid(entry: &Map<String, Value>) -> bool {
    let bps_ok = |key: &str| {
        entry
            .get(key)
            .and_then(Value::as_i64)
            .is_some_and(|v| (0..=10_000).contains(&v))
    };
    entry.len() == 3
        && bps_ok("irrf_bps")
        && bps_ok("csrf_bps")
        && entry.get("iss_retido").is_some_and(Value::is_boolean)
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
    let defaults = update.withholding_defaults.to_string();
    db::transaction(async |tx| save_profile_tx(tx, firm_id, user_id, expected_revision, update, defaults).await).await
}

/// Locks the profile, checks the revision, writes the next revision and records the activity.
async fn save_profile_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    expected_revision: i64,
    update: &ProfileUpdate,
    defaults: String,
) -> laravel::Result<i64> {
    let next = next_revision_tx(tx, firm_id, expected_revision).await?;
    write_profile_tx(tx, firm_id, user_id, update, defaults, next).await?;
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
                rbt12_override_month = $4::date, iss_mode = $5, iss_rate_bps = $6,
                iss_fixed_per_professional_cents = $7, iss_professionals_count = $8, presumption_bps = $9,
                irpj_bps = $10, irpj_additional_bps = $11, irpj_additional_threshold_cents = $12, csll_bps = $13,
                pis_bps = $14, cofins_bps = $15, das_due_day = $16, darf_due_day = $17, iss_due_day = $18,
                withholding_defaults = $19::jsonb, revision = $20, updated_by_user_id = $21, updated_at = now()
             WHERE firm_id = $1";

async fn write_profile_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    update: &ProfileUpdate,
    defaults: String,
    next: i64,
) -> laravel::Result<()> {
    tx.query(WRITE_PROFILE_SQL)
        .bind(firm_id)
        .bind(&update.simples_annex)
        .bind(update.rbt12_override_cents)
        .bind(update.rbt12_override_month.as_deref())
        .bind(&update.iss_mode)
        .bind(update.iss_rate_bps)
        .bind(update.iss_fixed_per_professional_cents)
        .bind(update.iss_professionals_count)
        .bind(update.presumption_bps)
        .bind(update.irpj_bps)
        .bind(update.irpj_additional_bps)
        .bind(update.irpj_additional_threshold_cents)
        .bind(update.csll_bps)
        .bind(update.pis_bps)
        .bind(update.cofins_bps)
        .bind(i32::from(update.das_due_day))
        .bind(i32::from(update.darf_due_day))
        .bind(i32::from(update.iss_due_day))
        .bind(&defaults)
        .bind(next)
        .bind(user_id)
        .update()
        .await?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------------
// The apuração
// ---------------------------------------------------------------------------------------------------------------------

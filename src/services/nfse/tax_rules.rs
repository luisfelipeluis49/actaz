//! The firm's answers to the tax questions of layout 1.02: how it pays IBS/CBS, the 30% reduction, the base of its
//! own PIS and COFINS, and the approximate total of Lei 12.741/2012 (#459, ADR 0086).
//!
//! Nothing here has a default. A missing answer is allowed while the firm sets up, and refused before an emission.

use laravel::db::Transaction;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::models::deadline_workflow::invalid;

use super::issuance::current_sao_paulo_iso;
use super::note_verify::extract_iso_date_prefix;
use super::own_taxes::OwnTaxBase;
use super::settings::FirmNfseSettings;

/// CST and cClassTrib of the 30% reduction for regulated professions (LC 214/2025, art. 127).
pub(super) const REDUCED: (&str, &str) = ("200", "200052");
/// CST and cClassTrib of the full rate.
pub(super) const FULL_RATE: (&str, &str) = ("000", "000001");

const MAX_SOURCE_CHARS: usize = 160;

/// Read as one JSON value (`TAX_RULES_JSON` of `settings_store`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaxRules {
    /// How a Simples firm pays IBS/CBS from 2027: `1` in the DAS, `2` CBS in the DAS and IBS outside it, `3` both outside.
    pub reg_ap_ibscbs_sn: Option<String>,
    pub ibscbs_reduction_confirmed_at: Option<String>,
    pub own_tax_base: Option<OwnTaxBase>,
    pub simples_effective_rate_bps: Option<i32>,
    /// `YYYY-MM` the effective rate is valid for.
    pub simples_effective_rate_month: Option<String>,
    pub approx_federal_bps: Option<i32>,
    pub approx_state_bps: Option<i32>,
    pub approx_city_bps: Option<i32>,
    pub approx_source: Option<String>,
    pub approx_source_date: Option<String>,
}

/// The same answers as typed in the settings form.
#[derive(Clone, Debug, Default)]
pub struct TaxRulesInput {
    pub reg_ap_ibscbs_sn: Option<String>,
    pub confirm_ibscbs_reduction: bool,
    pub own_tax_base: Option<String>,
    pub simples_effective_rate_bps: Option<i32>,
    pub simples_effective_rate_month: Option<String>,
    pub approx_federal_bps: Option<i32>,
    pub approx_state_bps: Option<i32>,
    pub approx_city_bps: Option<i32>,
    pub approx_source: Option<String>,
    pub approx_source_date: Option<String>,
}

pub(super) fn validate_tax_rules(input: &TaxRulesInput) -> laravel::Result<TaxRules> {
    let reg_ap_ibscbs_sn = filled(&input.reg_ap_ibscbs_sn);
    if reg_ap_ibscbs_sn
        .as_deref()
        .is_some_and(|v| !matches!(v, "1" | "2" | "3"))
    {
        return Err(invalid(
            "reg_ap_ibscbs_sn",
            "Selecione como o escritório recolhe IBS e CBS.",
        ));
    }
    let own_tax_base = match filled(&input.own_tax_base) {
        None => None,
        Some(raw) => Some(
            OwnTaxBase::from_db(&raw)
                .ok_or_else(|| invalid("own_tax_base", "Selecione a base de PIS e COFINS do escritório."))?,
        ),
    };
    let mut rules = TaxRules {
        reg_ap_ibscbs_sn,
        own_tax_base,
        ..TaxRules::default()
    };
    validate_effective_rate(input, &mut rules)?;
    validate_approximate(input, &mut rules)?;
    Ok(rules)
}

fn validate_effective_rate(input: &TaxRulesInput, rules: &mut TaxRules) -> laravel::Result<()> {
    let month = filled(&input.simples_effective_rate_month);
    let (rate, month) = match (input.simples_effective_rate_bps, month) {
        (None, None) => return Ok(()),
        (Some(rate), Some(month)) => (rate, month),
        (None, Some(_)) => {
            return Err(invalid(
                "simples_effective_rate_percent",
                "Informe a alíquota efetiva do mês escolhido.",
            ));
        }
        (Some(_), None) => {
            return Err(invalid(
                "simples_effective_rate_month",
                "Informe o mês em que a alíquota efetiva vale.",
            ));
        }
    };
    if !(1..=9_999).contains(&rate) {
        return Err(invalid(
            "simples_effective_rate_percent",
            "Informe uma alíquota efetiva entre 0,01% e 99,99%.",
        ));
    }
    if month.len() != 7 || extract_iso_date_prefix(&format!("{month}-01")).is_none() {
        return Err(invalid("simples_effective_rate_month", "Informe um mês válido."));
    }
    rules.simples_effective_rate_bps = Some(rate);
    rules.simples_effective_rate_month = Some(month);
    Ok(())
}

fn validate_approximate(input: &TaxRulesInput, rules: &mut TaxRules) -> laravel::Result<()> {
    let (source, date) = (filled(&input.approx_source), filled(&input.approx_source_date));
    let rates = [input.approx_federal_bps, input.approx_state_bps, input.approx_city_bps];
    if rates.iter().all(Option::is_none) && source.is_none() && date.is_none() {
        return Ok(());
    }
    let fields = ["approx_federal_percent", "approx_state_percent", "approx_city_percent"];
    for (field, rate) in fields.into_iter().zip(rates) {
        if !rate.is_some_and(|bps| (0..=10_000).contains(&bps)) {
            return Err(invalid(
                field,
                "Informe um percentual entre 0,00% e 100,00%. Se não houver tributo, escreva 0,00.",
            ));
        }
    }
    if rates[0] == Some(0) {
        return Err(invalid(fields[0], "O percentual federal deve ser maior que zero."));
    }
    if rates.iter().flatten().sum::<i32>() > 10_000 {
        return Err(invalid(fields[0], "A soma dos três percentuais passa de 100%."));
    }
    rules.approx_source = Some(checked_source(source)?);
    rules.approx_source_date = Some(checked_source_date(date)?);
    [rules.approx_federal_bps, rules.approx_state_bps, rules.approx_city_bps] = rates;
    Ok(())
}

fn checked_source(source: Option<String>) -> laravel::Result<String> {
    source
        .filter(|text| text.chars().count() <= MAX_SOURCE_CHARS)
        .ok_or_else(|| {
            invalid(
                "approx_source",
                "Informe a fonte dos percentuais (ex.: tabela usada pelo contador), com até 160 caracteres.",
            )
        })
}

fn checked_source_date(date: Option<String>) -> laravel::Result<String> {
    let date = date
        .and_then(|raw| extract_iso_date_prefix(&raw))
        .ok_or_else(|| invalid("approx_source_date", "Informe a data da fonte dos percentuais."))?;
    if current_sao_paulo_iso()
        .get(..10)
        .is_some_and(|today| date.as_str() > today)
    {
        return Err(invalid("approx_source_date", "A data da fonte não pode ser futura."));
    }
    Ok(date)
}

fn filled(raw: &Option<String>) -> Option<String> {
    raw.as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

/// What happens to the stored confirmation of the 30% reduction when the settings are saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ReductionConfirmation {
    Keep,
    Record,
    Clear,
}

/// Codes stored before stay valid until the firm changes them. New codes are the reduction, which an administrator
/// confirms, or the full rate.
pub(super) fn resolve_reduction(
    stored: &FirmNfseSettings,
    new: (Option<&str>, Option<&str>),
    confirm: bool,
) -> laravel::Result<ReductionConfirmation> {
    let (Some(cst), Some(class)) = new else {
        return Ok(ReductionConfirmation::Clear);
    };
    let unchanged = stored.ibscbs_cst.as_deref() == Some(cst) && stored.ibscbs_c_class_trib.as_deref() == Some(class);
    let confirmed = stored.tax_rules.ibscbs_reduction_confirmed_at.is_some();
    match (cst, class) {
        REDUCED if unchanged && (confirmed || !confirm) => Ok(ReductionConfirmation::Keep),
        REDUCED if confirm => Ok(ReductionConfirmation::Record),
        REDUCED => Err(invalid(
            "confirm_ibscbs_reduction",
            "Para usar a redução de 30% de IBS e CBS, um administrador deve confirmar que o escritório cumpre os cinco requisitos do art. 127 da LC 214/2025.",
        )),
        FULL_RATE => Ok(ReductionConfirmation::Clear),
        _ if unchanged => Ok(ReductionConfirmation::Clear),
        _ => Err(invalid(
            "ibscbs_c_class_trib",
            "Para honorários advocatícios, use a redução de 30% (CST 200, cClassTrib 200052) ou a alíquota cheia (CST 000, cClassTrib 000001).",
        )),
    }
}

/// Writes the answers beside the row that the same transaction has just saved.
pub(super) async fn store_tax_rules_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_id: i64,
    rules: &TaxRules,
    reduction: ReductionConfirmation,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE firm_nfse_settings
         SET reg_ap_ibscbs_sn = $1, own_tax_base = $2, simples_effective_rate_bps = $3,
             simples_effective_rate_month = $4, approx_federal_bps = $5, approx_state_bps = $6,
             approx_city_bps = $7, approx_source = $8, approx_source_date = $9::date,
             ibscbs_reduction_confirmed_at = CASE $10
                 WHEN 'keep' THEN ibscbs_reduction_confirmed_at WHEN 'record' THEN NOW() END,
             ibscbs_reduction_confirmed_by = CASE $10
                 WHEN 'keep' THEN ibscbs_reduction_confirmed_by WHEN 'record' THEN $11 END
         WHERE firm_id = $12",
    )
    .bind(rules.reg_ap_ibscbs_sn.as_deref())
    .bind(rules.own_tax_base.map(OwnTaxBase::as_db))
    .bind(rules.simples_effective_rate_bps)
    .bind(rules.simples_effective_rate_month.as_deref())
    .bind(rules.approx_federal_bps)
    .bind(rules.approx_state_bps)
    .bind(rules.approx_city_bps)
    .bind(rules.approx_source.as_deref())
    .bind(rules.approx_source_date.as_deref())
    .bind(match reduction {
        ReductionConfirmation::Keep => "keep",
        ReductionConfirmation::Record => "record",
        ReductionConfirmation::Clear => "clear",
    })
    .bind(actor_id)
    .bind(firm_id)
    .update()
    .await?;
    Ok(())
}

/// Changed tax answers as `{field: [before, after]}` for the activity log. The source is free text, so the log only
/// says that it changed.
pub(super) fn tax_changes(before: &FirmNfseSettings, after: &FirmNfseSettings) -> Value {
    let (before, after) = (tax_values(before), tax_values(after));
    let mut changes = Map::new();
    for (field, new) in after {
        let old = before.get(&field).cloned().unwrap_or(Value::Null);
        if old == new {
            continue;
        }
        let change = if field == "approx_source" {
            json!("changed")
        } else {
            json!([old, new])
        };
        changes.insert(field, change);
    }
    Value::Object(changes)
}

fn tax_values(settings: &FirmNfseSettings) -> Map<String, Value> {
    let mut values = match json!(settings.tax_rules) {
        Value::Object(values) => values,
        _ => Map::new(),
    };
    // The confirmation has its own entry, because the time of a new one is only known after the save.
    values.remove("ibscbs_reduction_confirmed_at");
    let others = [
        ("op_simp_nac", json!(settings.op_simp_nac)),
        ("reg_ap_trib_sn", json!(settings.reg_ap_trib_sn)),
        ("reg_esp_trib", json!(settings.reg_esp_trib)),
        ("iss_rate_bps", json!(settings.iss_rate_bps)),
        ("ibscbs_c_ind_op", json!(settings.ibscbs_c_ind_op)),
        ("ibscbs_cst", json!(settings.ibscbs_cst)),
        ("ibscbs_c_class_trib", json!(settings.ibscbs_c_class_trib)),
        ("own_pis_rate_bps", json!(settings.own_pis_rate_bps)),
        ("own_cofins_rate_bps", json!(settings.own_cofins_rate_bps)),
    ];
    values.extend(others.map(|(field, value)| (field.to_owned(), value)));
    values
}

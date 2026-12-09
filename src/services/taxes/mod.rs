//! Taxes on the firm's own revenue (#72, ADR 0072): the tax profile, the monthly apuração, the append-only "conferido"
//! snapshots and the accountant CSV. ESTIMATES only: nothing here files, pays or talks to a government system.
//!
//! The regime (`firms.tax_regime`) and the revenue recognition (`firms.revenue_recognition`) stay on `firms`; the
//! profile holds only rates and due days. Revenue comes from the finance module: received money (cash basis) or
//! issued invoices and titles (accrual), always net of reimbursements, client funds, transfers and personal items.
//! Credits come from the withholdings stored on issued invoices, never from the profile defaults.

pub mod calc;

use laravel::db::{self, FromRow};
use laravel::time::ToSpan;
use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::models::record_activity;
use crate::services::signing::sha256_hex;
use calc::{PresumidoRates, RULE_VERSION};

pub const SUBJECT_PROFILE: &str = "FirmTaxProfile";
pub const SUBJECT_CONFIRMATION: &str = "TaxPeriodConfirmation";

pub const REGIME_SIMPLES: &str = "simples_nacional";
pub const REGIME_PRESUMIDO: &str = "lucro_presumido";
pub const REGIME_MANUAL: &str = "lucro_real_manual";

/// Serializes cents as a JSON string, so a large amount never loses precision in the browser.
mod cents_str {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(value: &i64, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&value.to_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

mod opt_cents_str {
    use serde::Serializer;

    #[allow(clippy::ref_option)]
    pub fn serialize<S: Serializer>(value: &Option<i64>, serializer: S) -> Result<S::Ok, S::Error> {
        match value {
            Some(value) => serializer.serialize_str(&value.to_string()),
            None => serializer.serialize_none(),
        }
    }
}

pub fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = laravel::validation::InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

// ---------------------------------------------------------------------------------------------------------------------
// Firm facts and the profile
// ---------------------------------------------------------------------------------------------------------------------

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
    for (field, day) in [
        ("das_due_day", update.das_due_day),
        ("darf_due_day", update.darf_due_day),
        ("iss_due_day", update.iss_due_day),
    ] {
        if !(1..=31).contains(&day) {
            return Err(invalid(field, "Informe um dia entre 1 e 31."));
        }
    }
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
    let defaults = update
        .withholding_defaults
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
        let bps_ok = |key: &str| {
            entry
                .get(key)
                .and_then(Value::as_i64)
                .is_some_and(|v| (0..=10_000).contains(&v))
        };
        if entry.len() != 3
            || !bps_ok("irrf_bps")
            || !bps_ok("csrf_bps")
            || !entry.get("iss_retido").is_some_and(Value::is_boolean)
        {
            return Err(invalid("withholding_defaults", "Confira as retenções padrão."));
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
    let defaults = update.withholding_defaults.to_string();
    db::transaction(async |tx| {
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
        let next = current + 1;
        tx.query(
            "UPDATE firm_tax_profiles SET simples_annex = $2, rbt12_override_cents = $3,
                rbt12_override_month = $4::date, iss_mode = $5, iss_rate_bps = $6,
                iss_fixed_per_professional_cents = $7, iss_professionals_count = $8, presumption_bps = $9,
                irpj_bps = $10, irpj_additional_bps = $11, irpj_additional_threshold_cents = $12, csll_bps = $13,
                pis_bps = $14, cofins_bps = $15, das_due_day = $16, darf_due_day = $17, iss_due_day = $18,
                withholding_defaults = $19::jsonb, revision = $20, updated_by_user_id = $21, updated_at = now()
             WHERE firm_id = $1",
        )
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
    })
    .await
}

// ---------------------------------------------------------------------------------------------------------------------
// The apuração
// ---------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TaxLine {
    pub tribute: String,
    #[serde(with = "cents_str")]
    pub base_cents: i64,
    /// Rate applied, in parts per million (4.5 % = 45 000). 0 for a fixed amount.
    pub rate_ppm: i64,
    #[serde(with = "cents_str")]
    pub estimated_cents: i64,
    #[serde(with = "cents_str")]
    pub credit_cents: i64,
    #[serde(with = "cents_str")]
    pub net_due_cents: i64,
    #[serde(with = "cents_str")]
    pub excess_credit_cents: i64,
    pub due_on: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct Credits {
    #[serde(with = "cents_str")]
    pub irrf_cents: i64,
    #[serde(with = "cents_str")]
    pub csrf_cents: i64,
    #[serde(with = "cents_str")]
    pub iss_cents: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Rbt12 {
    #[serde(with = "cents_str")]
    pub cents: i64,
    /// `calculado` (previous 12 months), `informado` (profile override for this month) or `proporcional` (no history:
    /// the month's revenue × 12).
    pub source: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SimplesInfo {
    pub annex: String,
    pub bracket: usize,
    pub nominal_ppm: i64,
    #[serde(with = "cents_str")]
    pub deduction_cents: i64,
    pub effective_ppm: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TaxComputation {
    pub rule_version: String,
    /// `YYYY-MM`.
    pub period: String,
    pub regime: String,
    pub basis: String,
    pub profile_revision: i64,
    #[serde(with = "cents_str")]
    pub gross_revenue_cents: i64,
    pub rbt12: Option<Rbt12>,
    pub simples: Option<SimplesInfo>,
    pub lines: Vec<TaxLine>,
    pub credits: Credits,
    #[serde(with = "cents_str")]
    pub estimated_cents: i64,
    #[serde(with = "cents_str")]
    pub credits_applied_cents: i64,
    #[serde(with = "cents_str")]
    pub net_due_cents: i64,
    #[serde(with = "cents_str")]
    pub excess_credit_cents: i64,
    pub warnings: Vec<String>,
}

impl TaxComputation {
    /// Digest of the exact computed values: what a member saw on the page is what "conferido" stores.
    pub fn digest(&self) -> String {
        sha256_hex(serde_json::to_string(self).unwrap_or_default().as_bytes())
    }
}

pub fn today() -> laravel::Result<Date> {
    Ok(laravel::now().in_tz("America/Sao_Paulo")?.date())
}

/// First day of the current month in America/Sao_Paulo.
pub fn current_month() -> laravel::Result<Date> {
    let today = today()?;
    Date::new(today.year(), today.month(), 1).map_err(|_| laravel::abort(500))
}

pub fn parse_month(value: &str) -> Option<Date> {
    let (year, month) = value.trim().split_once('-')?;
    if year.len() != 4 || month.len() != 2 {
        return None;
    }
    Date::new(year.parse().ok()?, month.parse().ok()?, 1).ok()
}

pub fn month_label(date: Date) -> String {
    format!("{:04}-{:02}", date.year(), date.month())
}

fn next_month(date: Date) -> laravel::Result<Date> {
    Date::new(date.year(), date.month(), 1)
        .and_then(|first| first.checked_add(1.month()))
        .map_err(|_| laravel::abort(422))
}

fn months_before(date: Date, months: i32) -> laravel::Result<Date> {
    Date::new(date.year(), date.month(), 1)
        .and_then(|first| first.checked_sub(months.months()))
        .map_err(|_| laravel::abort(422))
}

#[derive(Clone, Debug, Default)]
struct Revenue {
    gross_cents: i64,
    credits: Credits,
}

/// Revenue and withholdings of `[from, until)`. Reimbursements, client funds, transfers and personal items never count.
async fn revenue(firm_id: i64, basis: &str, from: Date, until: Date) -> laravel::Result<Revenue> {
    let (from, until) = (from.to_string(), until.to_string());
    if basis == "caixa" {
        let received = db::query!(
            "SELECT COALESCE(sum(CASE WHEN e.direction = 'entrada' THEN e.amount_cents ELSE -e.amount_cents END), 0)::bigint
             FROM finance_entries e JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
             WHERE e.firm_id = {firm_id} AND e.occurred_on >= {from}::date AND e.occurred_on < {until}::date
               AND c.nature = 'receita' AND c.code <> 'reembolso_despesas'"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
        // The cash received is net of the withholdings. Each settled part of an invoice's fee title carries the same
        // share of the withheld amounts, taken from the cumulative settled total so the parts add up exactly.
        let invoices = db::query!(
            "SELECT i.irrf_cents, i.csrf_cents, i.iss_cents, t.amount_cents AS fee_net,
                COALESCE(sum(ev.principal) FILTER (WHERE ev.d < {from}::date), 0)::bigint AS settled_before,
                COALESCE(sum(ev.principal) FILTER (WHERE ev.d < {until}::date), 0)::bigint AS settled_until
             FROM invoices i
             JOIN finance_titles t ON t.firm_id = i.firm_id AND t.id = i.receivable_title_id
             LEFT JOIN LATERAL (
                SELECT e.occurred_on AS d, s.principal_cents AS principal
                  FROM finance_title_settlements s JOIN finance_entries e ON e.firm_id = s.firm_id AND e.id = s.entry_id
                 WHERE s.firm_id = i.firm_id AND s.title_id = i.receivable_title_id
                UNION ALL
                SELECT r.occurred_on, -s.principal_cents
                  FROM finance_title_settlements s JOIN finance_entries r ON r.firm_id = s.firm_id AND r.id = s.reversed_by_entry_id
                 WHERE s.firm_id = i.firm_id AND s.title_id = i.receivable_title_id
             ) ev ON TRUE
             WHERE i.firm_id = {firm_id} AND i.status = 'emitida' AND (i.irrf_cents + i.csrf_cents + i.iss_cents) > 0
             GROUP BY i.id, t.amount_cents"
        )
        .select_as::<(i64, i64, i64, i64, i64, i64)>()
        .await?;
        let mut credits = Credits::default();
        for (irrf, csrf, iss, fee_net, before, until_sum) in invoices {
            let part = |total: i64| {
                calc::round_div(i128::from(until_sum.max(0)) * i128::from(total), i128::from(fee_net))
                    - calc::round_div(i128::from(before.max(0)) * i128::from(total), i128::from(fee_net))
            };
            credits.irrf_cents += part(irrf);
            credits.csrf_cents += part(csrf);
            credits.iss_cents += part(iss);
        }
        let withheld = credits.irrf_cents + credits.csrf_cents + credits.iss_cents;
        Ok(Revenue {
            gross_cents: received + withheld,
            credits,
        })
    } else {
        // Same recognition as the accrual book: invoices by competence, titles without an issued invoice, and entries
        // that are not settlements of a title.
        let gross = db::query!(
            "SELECT (
                COALESCE((SELECT sum(CASE WHEN e.direction = 'entrada' THEN e.amount_cents ELSE -e.amount_cents END)
                   FROM finance_entries e JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
                  WHERE e.firm_id = {firm_id} AND e.competence_month >= {from}::date AND e.competence_month < {until}::date
                    AND c.nature = 'receita' AND c.code <> 'reembolso_despesas'
                    AND NOT EXISTS (SELECT 1 FROM finance_title_settlements s
                                     WHERE s.firm_id = e.firm_id AND (s.entry_id = e.id OR s.reversed_by_entry_id = e.id))), 0)
              + COALESCE((SELECT sum(i.gross_cents) FROM invoices i
                  WHERE i.firm_id = {firm_id} AND i.status = 'emitida'
                    AND i.competence_month >= {from}::date AND i.competence_month < {until}::date), 0)
              + COALESCE((SELECT sum(t.amount_cents) FROM finance_titles t
                   JOIN finance_categories c ON c.firm_id = t.firm_id AND c.id = t.category_id
                  WHERE t.firm_id = {firm_id} AND t.kind = 'receber' AND t.status <> 'cancelado'
                    AND t.competence_month >= {from}::date AND t.competence_month < {until}::date
                    AND c.nature = 'receita' AND c.code <> 'reembolso_despesas'
                    AND NOT EXISTS (SELECT 1 FROM invoices i
                                     WHERE i.firm_id = t.firm_id AND i.receivable_title_id = t.id AND i.status = 'emitida')), 0)
             )::bigint"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
        let (irrf, csrf, iss) = db::query!(
            "SELECT COALESCE(sum(irrf_cents), 0)::bigint, COALESCE(sum(csrf_cents), 0)::bigint, COALESCE(sum(iss_cents), 0)::bigint
             FROM invoices WHERE firm_id = {firm_id} AND status = 'emitida'
               AND competence_month >= {from}::date AND competence_month < {until}::date"
        )
        .select_one_as::<(i64, i64, i64)>()
        .await?
        .unwrap_or((0, 0, 0));
        Ok(Revenue {
            gross_cents: gross,
            credits: Credits {
                irrf_cents: irrf,
                csrf_cents: csrf,
                iss_cents: iss,
            },
        })
    }
}

/// First competence month with any revenue, to tell whether the 12 months before a period are fully known.
async fn first_revenue_month(firm_id: i64) -> laravel::Result<Option<Date>> {
    let first = db::query!(
        "SELECT LEAST(
            (SELECT min(e.competence_month) FROM finance_entries e JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
              WHERE e.firm_id = {firm_id} AND c.nature = 'receita' AND c.code <> 'reembolso_despesas'),
            (SELECT min(i.competence_month) FROM invoices i WHERE i.firm_id = {firm_id} AND i.status = 'emitida'),
            (SELECT min(t.competence_month) FROM finance_titles t WHERE t.firm_id = {firm_id} AND t.kind = 'receber' AND t.status <> 'cancelado')
         )::text"
    )
    .scalar::<Option<String>>()
    .await?
    .flatten();
    Ok(first.and_then(|value| value.parse::<Date>().ok()))
}

fn line(tribute: &str, base_cents: i64, rate_ppm: i64, estimated_cents: i64, due_on: Option<Date>) -> TaxLine {
    TaxLine {
        tribute: tribute.to_owned(),
        base_cents,
        rate_ppm,
        estimated_cents,
        credit_cents: 0,
        net_due_cents: estimated_cents,
        excess_credit_cents: 0,
        due_on: due_on.map(|date| date.to_string()),
    }
}

/// Credits `available` against a line: the credit never exceeds the estimate, and the rest is returned.
fn credit_line(line: &mut TaxLine, available: i64) -> i64 {
    let used = available.min(line.estimated_cents).max(0);
    line.credit_cents += used;
    line.net_due_cents = line.estimated_cents - line.credit_cents;
    available - used
}

/// Computes the month's estimate. `month` is the first day of the period. Fails with 422 when the module does not apply.
pub async fn compute(firm_id: i64, month: Date) -> laravel::Result<TaxComputation> {
    let fiscal = firm_fiscal(firm_id).await?;
    let regime = fiscal.regime.ok_or_else(|| {
        laravel::abort_with(
            422,
            "Os impostos do escritório não se aplicam a advogado autônomo (Carnê-Leão).",
        )
    })?;
    let profile = profile(firm_id).await?;
    let basis = fiscal.revenue_recognition.clone();
    let until = next_month(month)?;
    let current = revenue(firm_id, &basis, month, until).await?;
    let mut warnings = Vec::new();
    let mut lines = Vec::new();
    let mut rbt12 = None;
    let mut simples_info = None;
    let mut credits = current.credits.clone();
    let gross = current.gross_cents.max(0);

    match regime {
        REGIME_SIMPLES => {
            let window_start = months_before(month, 12)?;
            let overridden = match (&profile.rbt12_override_cents, &profile.rbt12_override_month) {
                (Some(cents), Some(override_month)) if *override_month == month.to_string() => Some(*cents),
                _ => None,
            };
            let rbt = if let Some(cents) = overridden {
                Rbt12 {
                    cents,
                    source: "informado".to_owned(),
                }
            } else {
                let computed = revenue(firm_id, &basis, window_start, month).await?.gross_cents.max(0);
                if computed == 0 && gross > 0 {
                    Rbt12 {
                        cents: gross.saturating_mul(12),
                        source: "proporcional".to_owned(),
                    }
                } else {
                    let known_since = first_revenue_month(firm_id).await?;
                    if known_since.is_none_or(|first| first > window_start) {
                        warnings.push("rbt12_historico_curto".to_owned());
                    }
                    Rbt12 {
                        cents: computed,
                        source: "calculado".to_owned(),
                    }
                }
            };
            let result = calc::simples_das(&profile.simples_annex, rbt.cents, gross)
                .ok_or_else(|| invalid("simples_annex", "Selecione o anexo III, IV ou V."))?;
            if result.above_limit {
                warnings.push("acima_limite_simples".to_owned());
            }
            if profile.simples_annex == "IV" {
                warnings.push("cpp_fora_do_das".to_owned());
            }
            simples_info = Some(SimplesInfo {
                annex: profile.simples_annex.clone(),
                bracket: result.bracket,
                nominal_ppm: result.nominal_ppm,
                deduction_cents: result.deduction_cents,
                effective_ppm: result.effective_ppm,
            });
            lines.push(line(
                "das",
                gross,
                result.effective_ppm,
                result.das_cents,
                calc::due_date(month, profile.das_due_day),
            ));
            rbt12 = Some(rbt);
            // The Simples Nacional collects everything in the DAS: clients do not withhold, so nothing is credited.
            credits = Credits::default();
        }
        REGIME_PRESUMIDO => {
            let rates = PresumidoRates {
                presumption_bps: profile.presumption_bps,
                irpj_bps: profile.irpj_bps,
                irpj_additional_bps: profile.irpj_additional_bps,
                irpj_additional_threshold_cents: profile.irpj_additional_threshold_cents,
                csll_bps: profile.csll_bps,
                pis_bps: profile.pis_bps,
                cofins_bps: profile.cofins_bps,
            };
            let result = calc::presumido(gross, &rates);
            let darf = calc::due_date(month, profile.darf_due_day);
            let ppm = |bps: i32| i64::from(bps) * 100;
            let iss_estimated = calc::iss(
                gross,
                &profile.iss_mode,
                profile.iss_rate_bps,
                profile.iss_fixed_per_professional_cents,
                profile.iss_professionals_count,
            );
            let mut irpj = line(
                "irpj",
                result.base_cents,
                ppm(profile.irpj_bps),
                result.irpj_cents,
                darf,
            );
            let mut additional = line(
                "irpj_adicional",
                (result.base_cents - profile.irpj_additional_threshold_cents).max(0),
                ppm(profile.irpj_additional_bps),
                result.irpj_additional_cents,
                darf,
            );
            let mut csll = line(
                "csll",
                result.base_cents,
                ppm(profile.csll_bps),
                result.csll_cents,
                darf,
            );
            let mut pis = line("pis", gross, ppm(profile.pis_bps), result.pis_cents, darf);
            let mut cofins = line("cofins", gross, ppm(profile.cofins_bps), result.cofins_cents, darf);
            let (iss_base, iss_rate) = if profile.iss_mode == "aliquota" {
                (gross, ppm(profile.iss_rate_bps))
            } else {
                (0, 0)
            };
            let mut iss_line = line(
                "iss",
                iss_base,
                iss_rate,
                iss_estimated,
                calc::due_date(month, profile.iss_due_day),
            );
            // Withholdings are credits: IRRF against IRPJ, CSRF split into CSLL / PIS / COFINS, ISS against ISS.
            let rest = credit_line(&mut irpj, credits.irrf_cents);
            let rest = credit_line(&mut additional, rest);
            let irrf_excess = rest;
            let (csll_part, pis_part, cofins_part) = calc::split_csrf(credits.csrf_cents);
            let csll_excess = credit_line(&mut csll, csll_part);
            let pis_excess = credit_line(&mut pis, pis_part);
            let cofins_excess = credit_line(&mut cofins, cofins_part);
            let iss_excess = credit_line(&mut iss_line, credits.iss_cents);
            // The excess is shown on the first line of its tribute; it is not carried to the next month (known gap).
            irpj.excess_credit_cents = irrf_excess;
            csll.excess_credit_cents = csll_excess;
            pis.excess_credit_cents = pis_excess;
            cofins.excess_credit_cents = cofins_excess;
            iss_line.excess_credit_cents = iss_excess;
            lines.extend([irpj, additional, csll, pis, cofins, iss_line]);
            warnings.push("irpj_csll_trimestral".to_owned());
        }
        _ => {
            warnings.push("apuracao_manual".to_owned());
        }
    }

    let estimated_cents = lines.iter().map(|l| l.estimated_cents).sum();
    let credits_applied_cents = lines.iter().map(|l| l.credit_cents).sum();
    let net_due_cents = lines.iter().map(|l| l.net_due_cents).sum();
    let excess_credit_cents = lines.iter().map(|l| l.excess_credit_cents).sum();
    Ok(TaxComputation {
        rule_version: RULE_VERSION.to_owned(),
        period: month_label(month),
        regime: regime.to_owned(),
        basis,
        profile_revision: profile.revision,
        gross_revenue_cents: gross,
        rbt12,
        simples: simples_info,
        lines,
        credits,
        estimated_cents,
        credits_applied_cents,
        net_due_cents,
        excess_credit_cents,
        warnings,
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// "Conferido" snapshots (append-only)
// ---------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, FromRow)]
pub struct ConfirmationRow {
    pub id: i64,
    pub sequence: i32,
    pub period: String,
    pub regime: String,
    pub basis: String,
    pub profile_revision: i64,
    #[serde(with = "cents_str")]
    pub gross_revenue_cents: i64,
    #[serde(with = "cents_str")]
    pub estimated_cents: i64,
    #[serde(with = "cents_str")]
    pub credits_cents: i64,
    #[serde(with = "cents_str")]
    pub net_due_cents: i64,
    pub computed_sha256: String,
    pub confirmed_by: Option<String>,
    pub confirmed_at: String,
}

/// Snapshots of the month, newest first. Firm-scoped.
pub async fn confirmations(firm_id: i64, month: Date) -> laravel::Result<Vec<ConfirmationRow>> {
    let month = month.to_string();
    db::query!(
        "SELECT c.id, c.sequence, to_char(c.period_month, 'YYYY-MM') AS period, c.regime, c.basis,
            c.profile_revision, c.gross_revenue_cents, c.estimated_cents, c.credits_cents, c.net_due_cents,
            c.computed_sha256, COALESCE(u.name, c.confirmed_by_pseudonym) AS confirmed_by,
            to_char(c.created_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS confirmed_at
         FROM tax_period_confirmations c LEFT JOIN users u ON u.id = c.confirmed_by_user_id
         WHERE c.firm_id = {firm_id} AND c.period_month = {month}::date ORDER BY c.sequence DESC"
    )
    .select_as::<ConfirmationRow>()
    .await
}

/// One snapshot with its stored computation, or `None` for a missing or foreign one.
pub async fn confirmation(firm_id: i64, id: i64) -> laravel::Result<Option<(ConfirmationRow, Value)>> {
    let Some(row) = db::query!(
        "SELECT c.id, c.sequence, to_char(c.period_month, 'YYYY-MM') AS period, c.regime, c.basis,
            c.profile_revision, c.gross_revenue_cents, c.estimated_cents, c.credits_cents, c.net_due_cents,
            c.computed_sha256, COALESCE(u.name, c.confirmed_by_pseudonym) AS confirmed_by,
            to_char(c.created_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS confirmed_at
         FROM tax_period_confirmations c LEFT JOIN users u ON u.id = c.confirmed_by_user_id
         WHERE c.firm_id = {firm_id} AND c.id = {id}"
    )
    .select_as::<ConfirmationRow>()
    .await?
    .into_iter()
    .next() else {
        return Ok(None);
    };
    let computed =
        db::query!("SELECT computed::text FROM tax_period_confirmations WHERE firm_id = {firm_id} AND id = {id}")
            .scalar::<String>()
            .await?
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .unwrap_or(Value::Null);
    Ok(Some((row, computed)))
}

/// Marks the month as "conferido": stores what the member saw. The profile row is locked and its revision checked
/// first, the month is recomputed in the same transaction, and a changed digest means the data moved under the member.
pub async fn confirm(
    firm_id: i64,
    user_id: i64,
    month: Date,
    expected_profile_revision: i64,
    expected_sha256: &str,
) -> laravel::Result<i64> {
    if month >= current_month()? {
        return Err(laravel::abort_with(
            422,
            "O mês ainda não terminou. Só é possível conferir meses já encerrados.",
        ));
    }
    profile(firm_id).await?;
    db::transaction(async |tx| {
        let revision = tx
            .query("SELECT revision FROM firm_tax_profiles WHERE firm_id = $1 FOR UPDATE")
            .bind(firm_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if revision != expected_profile_revision {
            return Err(laravel::abort_with(
                409,
                "O perfil tributário foi alterado em outra aba. Recarregue a página e tente novamente.",
            ));
        }
        let computation = compute(firm_id, month).await?;
        if computation.digest() != expected_sha256 {
            return Err(laravel::abort_with(
                409,
                "Os valores mudaram desde que você abriu a página. Recarregue e confira novamente.",
            ));
        }
        let month_text = month.to_string();
        let latest = tx
            .query(
                "SELECT sequence, computed_sha256 FROM tax_period_confirmations
                 WHERE firm_id = $1 AND period_month = $2::date ORDER BY sequence DESC LIMIT 1",
            )
            .bind(firm_id)
            .bind(&month_text)
            .select_as::<(i32, String)>()
            .await?
            .into_iter()
            .next();
        if latest
            .as_ref()
            .is_some_and(|(_, digest)| *digest == computation.digest())
        {
            return Err(laravel::abort_with(
                409,
                "Este mês já foi conferido com estes mesmos valores.",
            ));
        }
        let sequence = latest.map_or(1, |(sequence, _)| sequence + 1);
        let computed = serde_json::to_string(&computation).map_err(|_| laravel::abort(500))?;
        let id = tx
            .query(
                "INSERT INTO tax_period_confirmations (firm_id, period_month, sequence, regime, basis, rule_version,
                    profile_revision, gross_revenue_cents, estimated_cents, credits_cents, net_due_cents, computed,
                    computed_sha256, confirmed_by_user_id)
                 VALUES ($1, $2::date, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12::jsonb, $13, $14) RETURNING id",
            )
            .bind(firm_id)
            .bind(&month_text)
            .bind(sequence)
            .bind(&computation.regime)
            .bind(&computation.basis)
            .bind(&computation.rule_version)
            .bind(computation.profile_revision)
            .bind(computation.gross_revenue_cents)
            .bind(computation.estimated_cents)
            .bind(computation.credits_applied_cents)
            .bind(computation.net_due_cents)
            .bind(&computed)
            .bind(computation.digest())
            .bind(user_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
        record_activity(
            Some(firm_id),
            Some(user_id),
            "tax.period.confirmed",
            Some(SUBJECT_CONFIRMATION),
            Some(id),
            json!({"period": computation.period, "sequence": sequence}),
        )
        .await?;
        Ok(id)
    })
    .await
}

// ---------------------------------------------------------------------------------------------------------------------
// Export and member removal
// ---------------------------------------------------------------------------------------------------------------------

pub const TRIBUTE_LABELS: [(&str, &str); 7] = [
    ("das", "DAS (Simples Nacional)"),
    ("irpj", "IRPJ"),
    ("irpj_adicional", "Adicional de IRPJ"),
    ("csll", "CSLL"),
    ("pis", "PIS"),
    ("cofins", "COFINS"),
    ("iss", "ISS"),
];

/// CSV of the month's computation, in cents. Every text cell goes through the formula-neutralising cell writer.
pub async fn month_csv(firm_id: i64, month: Date) -> laravel::Result<(String, usize)> {
    let computation = compute(firm_id, month).await?;
    let latest = confirmations(firm_id, month).await?.into_iter().next();
    let conferido = match &latest {
        Some(row) if row.computed_sha256 == computation.digest() => format!("conferido #{}", row.sequence),
        Some(row) => format!("alterado após conferência #{}", row.sequence),
        None => "não conferido".to_owned(),
    };
    let cell = crate::services::export_guard::csv_cell;
    let mut csv = String::from(
        "periodo,regime,base_reconhecimento,tributo,base_centavos,aliquota_ppm,estimado_centavos,credito_retencoes_centavos,liquido_centavos,vencimento,situacao,aviso\r\n",
    );
    for line in &computation.lines {
        let label = TRIBUTE_LABELS
            .iter()
            .find(|(code, _)| *code == line.tribute)
            .map_or(line.tribute.as_str(), |(_, label)| *label);
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{}\r\n",
            cell(&computation.period),
            cell(&computation.regime),
            cell(&computation.basis),
            cell(label),
            line.base_cents,
            line.rate_ppm,
            line.estimated_cents,
            line.credit_cents,
            line.net_due_cents,
            cell(line.due_on.as_deref().unwrap_or("")),
            cell(&conferido),
            cell("estimativa — confirme com seu contador"),
        ));
    }
    let rows = computation.lines.len();
    Ok((csv, rows))
}

/// Member removal: the user id leaves the profile and the snapshots, which keep a pseudonym instead.
pub async fn pseudonymize_member_in(firm_id: i64, user_id: i64, pseudonym: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE firm_tax_profiles SET updated_by_user_id = NULL WHERE firm_id = {firm_id} AND updated_by_user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE tax_period_confirmations SET confirmed_by_user_id = NULL, confirmed_by_pseudonym = {pseudonym}
         WHERE firm_id = {firm_id} AND confirmed_by_user_id = {user_id}"
    )
    .update()
    .await?;
    Ok(())
}

/// Parses a percentage typed by a member ("5", "2,5", "0.65") into basis points. At most two decimals, 0–100 %.
pub fn parse_percent_bps(value: &str) -> Option<i32> {
    let value = value.trim().trim_end_matches('%').trim().replace(',', ".");
    let (whole, fraction) = value.split_once('.').unwrap_or((value.as_str(), ""));
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > 2
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let fraction_bps = match fraction.len() {
        0 => 0,
        1 => fraction.parse::<i32>().ok()?.checked_mul(10)?,
        _ => fraction.parse::<i32>().ok()?,
    };
    whole
        .parse::<i32>()
        .ok()?
        .checked_mul(100)?
        .checked_add(fraction_bps)
        .filter(|bps| (0..=10_000).contains(bps))
}

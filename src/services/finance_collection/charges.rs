use std::str::FromStr;

use laravel::db::{self, FromRow, Transaction};
use laravel::time::ToSpan;
use laravel::time::civil::Date;
use num_bigint::{BigInt, Sign};
use num_integer::Integer;
use serde::Serialize;
use serde_json::json;

use super::*;
use crate::services::finance::FinanceTitle;
use crate::services::finance::parse_brl_cents;

const LIMIT_ERROR: &str = "Cálculo dos encargos excedeu o limite.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChargeBreakdown {
    pub principal_cents: i64,
    pub correction_cents: i64,
    pub interest_cents: i64,
    pub multa_cents: i64,
    pub total_cents: i64,
}

#[derive(Debug, Serialize)]
pub struct ChargePreview {
    pub title_id: i64,
    pub principal_cents: String,
    pub correction_cents: String,
    pub interest_cents: String,
    pub multa_cents: String,
    pub extra_cents: String,
    pub error: Option<String>,
}

#[derive(FromRow, Serialize)]
pub struct ChargeConfig {
    pub title_id: i64,
    pub multa_bps: i32,
    pub encargos_mode: String,
    pub contratual_monthly_bps: Option<i32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MultaBand {
    Allowed,
    Warning,
    Blocked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncargosMode {
    Legal,
    Contractual,
    None,
}

#[derive(Clone, Debug)]
struct ExactRatio {
    numerator: BigInt,
    denominator: BigInt,
}

impl ExactRatio {
    fn new(mut numerator: BigInt, mut denominator: BigInt) -> Self {
        if denominator.sign() == Sign::Minus {
            numerator = -numerator;
            denominator = -denominator;
        }
        let divisor = numerator.gcd(&denominator);
        Self {
            numerator: numerator / &divisor,
            denominator: denominator / divisor,
        }
    }

    fn integer(value: i64) -> Self {
        Self::new(BigInt::from(value), BigInt::from(1_i8))
    }

    fn add(&self, other: &Self) -> Self {
        Self::new(
            &self.numerator * &other.denominator + &other.numerator * &self.denominator,
            &self.denominator * &other.denominator,
        )
    }

    fn subtract(&self, other: &Self) -> Self {
        Self::new(
            &self.numerator * &other.denominator - &other.numerator * &self.denominator,
            &self.denominator * &other.denominator,
        )
    }

    fn multiply(&self, other: &Self) -> Self {
        Self::new(
            &self.numerator * &other.numerator,
            &self.denominator * &other.denominator,
        )
    }

    fn round_half_up_to_i64(&self) -> Result<i64, String> {
        let mut rounded = &self.numerator / &self.denominator;
        let remainder = &self.numerator % &self.denominator;
        if remainder.magnitude() * 2_u8 >= *self.denominator.magnitude() {
            match self.numerator.sign() {
                Sign::Minus => rounded -= 1,
                Sign::Plus => rounded += 1,
                Sign::NoSign => {}
            }
        }
        rounded.to_string().parse::<i64>().map_err(|_| LIMIT_ERROR.to_owned())
    }
}

#[derive(FromRow)]
struct StoredChargeConfig {
    title_id: i64,
    multa_bps: i32,
    encargos_mode: String,
    contratual_monthly_bps: Option<i32>,
}

/// One calendar-month slice of a late-payment period, with its day counts.
struct MonthSpan {
    month: Date,
    end: Date,
    days: i64,
    days_in_month: i64,
}

/// Running index factor and simple-interest sums accumulated month by month.
struct PeriodAccumulator {
    factor: ExactRatio,
    legal_interest: ExactRatio,
    contractual_interest: ExactRatio,
}

pub fn multa_band(multa_bps: i32) -> MultaBand {
    match multa_bps {
        0..=1000 => MultaBand::Allowed,
        1001..=10000 => MultaBand::Warning,
        _ => MultaBand::Blocked,
    }
}

fn encargos_mode(value: &str) -> EncargosMode {
    match value {
        "contratual" => EncargosMode::Contractual,
        "nenhum" => EncargosMode::None,
        _ => EncargosMode::Legal,
    }
}

fn index_rate(indices: &[IndexRate], month: Date, series: &str) -> Result<i64, String> {
    indices
        .iter()
        .find(|rate| rate.month == month && rate.series == series)
        .map(|rate| rate.rate_ppm)
        .ok_or_else(|| format!("índice de {:02}/{:04} não cadastrado", month.month(), month.year()))
}

fn month_span(day: Date, paid_on: Date) -> Result<MonthSpan, String> {
    let month = Date::new(day.year(), day.month(), 1).expect("valid month");
    let next_month = month.checked_add(1.month()).map_err(|_| "Data inválida".to_owned())?;
    let end = std::cmp::min(next_month, paid_on);
    Ok(MonthSpan {
        month,
        end,
        days: i64::from((end - day).get_days()),
        days_in_month: i64::from(month.days_in_month()),
    })
}

/// Prorated monthly IPCA correction factor for one month slice.
fn ipca_factor(indices: &[IndexRate], span: &MonthSpan) -> Result<ExactRatio, String> {
    let ppm = index_rate(indices, span.month, "ipca")?;
    if ppm <= -1_000_000 {
        return Err("Taxa IPCA inválida.".into());
    }
    let prorated_rate = ExactRatio::new(
        BigInt::from(ppm) * BigInt::from(span.days),
        BigInt::from(1_000_000_i64) * BigInt::from(span.days_in_month),
    );
    Ok(ExactRatio::integer(1).add(&prorated_rate))
}

impl PeriodAccumulator {
    fn new() -> Self {
        Self {
            factor: ExactRatio::integer(1),
            legal_interest: ExactRatio::integer(0),
            contractual_interest: ExactRatio::integer(0),
        }
    }

    fn add_period(
        &mut self,
        span: &MonthSpan,
        mode: EncargosMode,
        contractual_monthly_bps: Option<i32>,
        indices: &[IndexRate],
    ) -> Result<(), String> {
        if mode == EncargosMode::Legal {
            self.factor = self.factor.multiply(&ipca_factor(indices, span)?);
        }
        match mode {
            EncargosMode::Legal => self.add_legal_interest(indices, span)?,
            EncargosMode::Contractual => self.add_contractual_interest(contractual_monthly_bps, span)?,
            EncargosMode::None => {}
        }
        Ok(())
    }

    fn add_legal_interest(&mut self, indices: &[IndexRate], span: &MonthSpan) -> Result<(), String> {
        let rate = index_rate(indices, span.month, "taxa_legal")?.max(0);
        let period_interest = ExactRatio::new(
            BigInt::from(rate) * BigInt::from(span.days),
            BigInt::from(1_000_000_i64) * BigInt::from(span.days_in_month),
        );
        self.legal_interest = self.legal_interest.add(&period_interest);
        Ok(())
    }

    fn add_contractual_interest(&mut self, monthly_bps: Option<i32>, span: &MonthSpan) -> Result<(), String> {
        let bps = monthly_bps.ok_or_else(|| "Informe a taxa mensal contratual.".to_owned())?;
        let period_interest = ExactRatio::new(
            BigInt::from(bps) * BigInt::from(span.days),
            BigInt::from(10_000_i64) * BigInt::from(span.days_in_month),
        );
        self.contractual_interest = self.contractual_interest.add(&period_interest);
        Ok(())
    }
}

/// Computes late charges exactly from decimal index rates; rounds each cent component once.
pub fn compute_charges(
    principal_cents: i64,
    due_on: Date,
    paid_on: Date,
    multa_bps: i32,
    mode: EncargosMode,
    contractual_monthly_bps: Option<i32>,
    indices: &[IndexRate],
) -> Result<ChargeBreakdown, String> {
    if principal_cents < 0 || !(0..=10000).contains(&multa_bps) {
        return Err("Parâmetros de encargos inválidos.".into());
    }
    if paid_on <= due_on {
        return Ok(ChargeBreakdown {
            principal_cents,
            correction_cents: 0,
            interest_cents: 0,
            multa_cents: 0,
            total_cents: principal_cents,
        });
    }
    let totals = accumulate_periods(due_on, paid_on, mode, contractual_monthly_bps, indices)?;
    settle_charges(principal_cents, multa_bps, mode, &totals)
}

fn accumulate_periods(
    due_on: Date,
    paid_on: Date,
    mode: EncargosMode,
    contractual_monthly_bps: Option<i32>,
    indices: &[IndexRate],
) -> Result<PeriodAccumulator, String> {
    let mut totals = PeriodAccumulator::new();
    let mut day = due_on;
    while day < paid_on {
        let span = month_span(day, paid_on)?;
        totals.add_period(&span, mode, contractual_monthly_bps, indices)?;
        day = span.end;
    }
    Ok(totals)
}

fn settle_charges(
    principal_cents: i64,
    multa_bps: i32,
    mode: EncargosMode,
    totals: &PeriodAccumulator,
) -> Result<ChargeBreakdown, String> {
    let principal = ExactRatio::integer(principal_cents);
    let corrected = principal.multiply(&totals.factor);
    let correction = corrected.subtract(&principal).round_half_up_to_i64()?;
    let interest_rate = if mode == EncargosMode::Legal {
        &totals.legal_interest
    } else {
        &totals.contractual_interest
    };
    let interest = corrected.multiply(interest_rate).round_half_up_to_i64()?;
    let multa = principal
        .multiply(&ExactRatio::new(BigInt::from(multa_bps), BigInt::from(10_000_i64)))
        .round_half_up_to_i64()?;
    let total = i128::from(principal_cents) + i128::from(correction) + i128::from(interest) + i128::from(multa);
    Ok(ChargeBreakdown {
        principal_cents,
        correction_cents: correction,
        interest_cents: interest,
        multa_cents: multa,
        total_cents: i64::try_from(total).map_err(|_| LIMIT_ERROR.to_owned())?,
    })
}

fn validate_charge_settings(
    multa_bps: i32,
    mode: &str,
    monthly_bps: Option<i32>,
    confirm_warning: bool,
) -> laravel::Result<()> {
    match multa_band(multa_bps) {
        MultaBand::Blocked => return Err(laravel::validation::InvalidInput::new().into()),
        MultaBand::Warning if !confirm_warning => return Err(laravel::validation::InvalidInput::new().into()),
        _ => {}
    }
    if !matches!(mode, "legal" | "contratual" | "nenhum")
        || (mode == "contratual") != monthly_bps.is_some()
        || monthly_bps.is_some_and(|rate| !(0..=10_000).contains(&rate))
    {
        return Err(laravel::validation::InvalidInput::new().into());
    }
    Ok(())
}

pub async fn save_charges(
    firm_id: i64,
    title_id: i64,
    multa_bps: i32,
    mode: &str,
    monthly_bps: Option<i32>,
    confirm_warning: bool,
    user_id: i64,
) -> laravel::Result<()> {
    validate_charge_settings(multa_bps, mode, monthly_bps, confirm_warning)?;
    db::transaction(async |tx| save_charges_tx(tx, firm_id, title_id, multa_bps, mode, monthly_bps, user_id).await)
        .await
}

async fn save_charges_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    multa_bps: i32,
    mode: &str,
    monthly_bps: Option<i32>,
    user_id: i64,
) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    tx.query("SELECT id FROM finance_titles WHERE firm_id=$1 AND id=$2 AND kind='receber' FOR UPDATE")
        .bind(firm_id)
        .bind(title_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    tx.query("INSERT INTO finance_title_charges(firm_id,title_id,multa_bps,encargos_mode,contratual_monthly_bps) VALUES($1,$2,$3,$4,$5)
            ON CONFLICT(firm_id,title_id) DO UPDATE SET multa_bps=EXCLUDED.multa_bps,encargos_mode=EXCLUDED.encargos_mode,contratual_monthly_bps=EXCLUDED.contratual_monthly_bps,updated_at=now()")
        .bind(firm_id)
        .bind(title_id)
        .bind(multa_bps)
        .bind(mode)
        .bind(monthly_bps)
        .insert()
        .await?;
    tx.query("INSERT INTO activity_log(firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES($1,$2,'finance.title.charges_saved','FinanceTitle',$3,$4,now())")
        .bind(firm_id)
        .bind(user_id)
        .bind(title_id)
        .bind(json!({"kind":"receber"}))
        .insert()
        .await?;
    Ok(())
}

pub async fn charge_settings(firm_id: i64) -> laravel::Result<Vec<ChargeConfig>> {
    db::query!("SELECT title_id,multa_bps,encargos_mode,contratual_monthly_bps FROM finance_title_charges WHERE firm_id={firm_id}")
        .select_as::<ChargeConfig>().await
}

/// Builds the API preview row; a computation error keeps the principal and zeroes the components.
fn charge_preview(title_id: i64, principal_cents: i64, result: Result<ChargeBreakdown, String>) -> ChargePreview {
    match result {
        Ok(breakdown) => ChargePreview {
            title_id,
            principal_cents: breakdown.principal_cents.to_string(),
            correction_cents: breakdown.correction_cents.to_string(),
            interest_cents: breakdown.interest_cents.to_string(),
            multa_cents: breakdown.multa_cents.to_string(),
            extra_cents: (breakdown.total_cents - breakdown.principal_cents).to_string(),
            error: None,
        },
        Err(error) => ChargePreview {
            title_id,
            principal_cents: principal_cents.to_string(),
            correction_cents: "0".into(),
            interest_cents: "0".into(),
            multa_cents: "0".into(),
            extra_cents: "0".into(),
            error: Some(error),
        },
    }
}

async fn indices_for_titles(firm_id: i64, titles: &[FinanceTitle], paid_on: Date) -> laravel::Result<Vec<IndexRate>> {
    let first_due = titles
        .iter()
        .filter_map(|title| Date::from_str(&title.due_on).ok())
        .min();
    let Some(first_due) = first_due else {
        return Ok(Vec::new());
    };
    let first = Date::new(first_due.year(), first_due.month(), 1).map_err(|_| laravel::abort(500))?;
    let last = Date::new(paid_on.year(), paid_on.month(), 1).map_err(|_| laravel::abort(500))?;
    db::query!("SELECT series,month,rate_ppm FROM economic_indices WHERE firm_id={firm_id} AND month BETWEEN {first} AND {last}")
        .select_as::<IndexRate>().await
}

fn preview_for_title(
    title: &FinanceTitle,
    configs: &[StoredChargeConfig],
    indices: &[IndexRate],
    paid_on: Date,
) -> ChargePreview {
    let principal = title.outstanding_cents.parse::<i64>().unwrap_or(0);
    let due = Date::from_str(&title.due_on).unwrap_or(paid_on);
    let settings = configs.iter().find(|config| config.title_id == title.id);
    let multa_bps = settings.map_or(0, |config| config.multa_bps);
    let mode = encargos_mode(settings.map_or("legal", |config| config.encargos_mode.as_str()));
    let monthly = settings.and_then(|config| config.contratual_monthly_bps);
    let result = compute_charges(principal, due, paid_on, multa_bps, mode, monthly, indices);
    charge_preview(title.id, principal, result)
}

pub async fn charge_previews(
    firm_id: i64,
    titles: &[FinanceTitle],
    paid_on: Date,
) -> laravel::Result<Vec<ChargePreview>> {
    let configs = db::query!("SELECT title_id,multa_bps,encargos_mode,contratual_monthly_bps FROM finance_title_charges WHERE firm_id={firm_id}")
        .select_as::<StoredChargeConfig>().await?;
    let indices = indices_for_titles(firm_id, titles, paid_on).await?;
    Ok(titles
        .iter()
        .map(|title| preview_for_title(title, &configs, &indices, paid_on))
        .collect())
}

pub async fn charge_preview_for_title(
    firm_id: i64,
    title_id: i64,
    principal_cents: i64,
    paid_on: Date,
) -> laravel::Result<ChargePreview> {
    let title = db::query!("SELECT t.due_on::text,t.amount_cents-COALESCE(sum(s.principal_cents) FILTER (WHERE s.reversed_by_entry_id IS NULL),0)::bigint AS outstanding
        FROM finance_titles t LEFT JOIN finance_title_settlements s ON s.firm_id=t.firm_id AND s.title_id=t.id
        WHERE t.firm_id={firm_id} AND t.id={title_id} AND t.kind='receber' AND t.status IN ('aberto','parcial')
        GROUP BY t.id").select_one_as::<(String,i64)>().await?.ok_or_else(||laravel::abort(404))?;
    if principal_cents <= 0 || principal_cents > title.1 {
        return Err(laravel::validation::InvalidInput::new().into());
    }
    let due = Date::from_str(&title.0).map_err(|_| laravel::abort(500))?;
    let config = db::query!("SELECT multa_bps,encargos_mode,contratual_monthly_bps FROM finance_title_charges WHERE firm_id={firm_id} AND title_id={title_id}")
        .select_one_as::<(i32,String,Option<i32>)>().await?;
    let (multa, mode, monthly) = config.unwrap_or((0, "legal".into(), None));
    let mode = encargos_mode(&mode);
    let indices = title_indices(firm_id, due, paid_on).await?;
    let result = compute_charges(principal_cents, due, paid_on, multa, mode, monthly, &indices);
    Ok(charge_preview(title_id, principal_cents, result))
}

pub fn billing_reference_cent(value: &str) -> Option<i64> {
    parse_brl_cents(value)
}

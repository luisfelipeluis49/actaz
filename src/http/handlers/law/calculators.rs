//! Legal calculators (#69, ADR 0070): correction and interest, labour severance, percentage fee and instalments.
//!
//! Pure computation. Each POST renders the page once with the result and stores nothing, so no client figure is
//! written to the database or the activity log. Results carry financial data, so pages are `private, no-store` with an
//! encrypted history. Gated by `calculadoras.usar`; a viewer without it gets 403 on every route.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil::Date;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{Firm, FirmUser, User};
use crate::services::calculators::fixed::Ratio;
use crate::services::calculators::severance::{self as severance_calc, SeveranceInput, SeveranceResult};
use crate::services::calculators::{
    self, AmortizationSystem, CalcError, CorrectionResult, InstallmentPlan, InterestMode, MonthlyIndex, USE_PERMISSION,
};
use crate::services::crm_funnel::field_error;
use crate::support::money::parse_brl_cents;

const PAGE: &str = "Erp/Law/Calculadoras/Index";

#[laravel::input]
#[validate(authenticated)]
pub struct CorrectionForm {
    pub principal: String,
    /// `yyyy-mm-dd` from a date field.
    pub start: String,
    pub end: String,
    /// One month per line: `MM/AAAA | taxa %`, covering the months after the start month up to the end month.
    pub indices: String,
    pub interest_rate: String,
    /// `simple` or `compound`.
    pub interest_mode: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct SeveranceForm {
    pub salary: String,
    pub admission: String,
    pub dismissal: String,
    pub fgts_balance: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct FeeForm {
    pub base: String,
    pub percent: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct InstallmentForm {
    pub principal: String,
    pub months: String,
    pub rate: String,
    /// `price` or `sac`.
    pub system: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FeeResult {
    pub base: i64,
    pub percent_ppm: i64,
    pub fee: i64,
}

/// The one result a page shows, tagged with the calculator that produced it.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum CalcOutput {
    Correction(CorrectionResult),
    Severance(SeveranceResult),
    Fee(FeeResult),
    Installments(InstallmentPlan),
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = authorized_firm(&user).await?;
    render(&ctx.firm, "correcao", None)
}

pub async fn correction(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<CorrectionForm>,
) -> laravel::Result<Page> {
    let ctx = authorized_firm(&user).await?;
    let principal = money("principal", &input.principal)?;
    let start = date("start", &input.start)?;
    let end = date("end", &input.end)?;
    let indices = parse_indices(&input.indices)?;
    let interest_rate = percent("interest_rate", &input.interest_rate)?;
    let mode = match input.interest_mode.trim() {
        "simple" => InterestMode::Simple,
        "compound" => InterestMode::Compound,
        _ => return Err(field_error("interest_mode", "Escolha juros simples ou compostos.")),
    };

    let result = calculators::correct_debt(principal, start, end, &indices, interest_rate, mode).map_err(calc_error)?;
    render(&ctx.firm, "correcao", Some(CalcOutput::Correction(result)))
}

pub async fn severance(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<SeveranceForm>,
) -> laravel::Result<Page> {
    let ctx = authorized_firm(&user).await?;
    let input = SeveranceInput {
        salary: money("salary", &input.salary)?,
        admission: date("admission", &input.admission)?,
        dismissal: date("dismissal", &input.dismissal)?,
        fgts_balance: optional_money("fgts_balance", &input.fgts_balance)?,
    };
    let result = severance_calc::severance(&input).map_err(calc_error)?;
    render(&ctx.firm, "verbas", Some(CalcOutput::Severance(result)))
}

pub async fn fee(Authenticated(user): Authenticated<User>, Valid(input): Valid<FeeForm>) -> laravel::Result<Page> {
    let ctx = authorized_firm(&user).await?;
    let base = money("base", &input.base)?;
    let percent_value = percent("percent", &input.percent)?;
    let fee = calculators::percentage_fee(base, percent_value).map_err(calc_error)?;
    let result = FeeResult {
        base,
        percent_ppm: percent_value.ppm(),
        fee,
    };
    render(&ctx.firm, "honorarios", Some(CalcOutput::Fee(result)))
}

pub async fn installments(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<InstallmentForm>,
) -> laravel::Result<Page> {
    let ctx = authorized_firm(&user).await?;
    let principal = money("principal", &input.principal)?;
    let rate = percent("rate", &input.rate)?;
    let months = input
        .months
        .trim()
        .parse::<u32>()
        .map_err(|_| field_error("months", "Informe um número de parcelas entre 1 e 360."))?;
    let system = match input.system.trim() {
        "price" => AmortizationSystem::Price,
        "sac" => AmortizationSystem::Sac,
        _ => return Err(field_error("system", "Escolha a Tabela Price ou o SAC.")),
    };
    let plan = calculators::installment_plan(principal, months, rate, system).map_err(calc_error)?;
    render(&ctx.firm, "parcelas", Some(CalcOutput::Installments(plan)))
}

/// Resolves the firm and requires `calculadoras.usar` in it. Returns 403 for everyone else.
async fn authorized_firm(user: &User) -> laravel::Result<FirmContext> {
    let ctx = FirmContext::resolve_for_user(user).await?;
    if !FirmUser::user_has_permission(user.id, ctx.firm.id, USE_PERMISSION).await? {
        return Err(laravel::abort(403));
    }
    Ok(ctx)
}

fn render(firm: &Firm, tab: &str, result: Option<CalcOutput>) -> laravel::Result<Page> {
    Ok(inertia::render(
        PAGE,
        props! {
            firm => firm,
            tab => tab,
            result => result,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub fn money(field: &'static str, value: &str) -> laravel::Result<i64> {
    let cents =
        parse_brl_cents(value).ok_or_else(|| field_error(field, "Informe um valor em reais, como 1.234,56."))?;
    calculators::check_amount(field, cents).map_err(calc_error)
}

pub fn optional_money(field: &'static str, value: &str) -> laravel::Result<i64> {
    if value.trim().is_empty() {
        return Ok(0);
    }
    money(field, value)
}

pub fn date(field: &'static str, value: &str) -> laravel::Result<Date> {
    value
        .trim()
        .parse::<Date>()
        .map_err(|_| field_error(field, "Informe uma data válida."))
}

pub fn percent(field: &'static str, value: &str) -> laravel::Result<Ratio> {
    Ratio::parse_percent(value)
        .ok_or_else(|| field_error(field, "Informe um percentual com até quatro casas, como 1,5."))
}

/// Parses `MM/AAAA | taxa %` lines. Blank lines are skipped; any other shape is an error.
fn parse_indices(value: &str) -> laravel::Result<Vec<MonthlyIndex>> {
    let format_error = || field_error("indices", "Use o formato MM/AAAA | taxa, uma linha por mês.");
    value
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (month_text, rate_text) = line.split_once('|').ok_or_else(format_error)?;
            let (month, year) = month_text.trim().split_once('/').ok_or_else(format_error)?;
            let month: u32 = month.trim().parse().map_err(|_| format_error())?;
            let year: i32 = year.trim().parse().map_err(|_| format_error())?;
            if !(1..=12).contains(&month) || !(1900..=2200).contains(&year) {
                return Err(format_error());
            }
            let rate = Ratio::parse_percent(rate_text).ok_or_else(format_error)?;
            Ok(MonthlyIndex { year, month, rate })
        })
        .collect()
}

/// Maps a calculator failure to the pt-BR message for its field. The field names match the form inputs.
pub fn calc_error(error: CalcError) -> laravel::Error {
    let message = match (error.field, error.reason) {
        (_, "order") => "A data final deve ser igual ou posterior à data inicial.",
        (_, "period") => "O período é longo demais para este cálculo.",
        (_, "index_months") => "Informe exatamente um índice por mês: do mês seguinte ao inicial até o mês final.",
        ("percent", "rate") => "Informe um percentual maior que zero e de até 100%.",
        (_, "rate") => "Informe uma taxa de 0% a 10% ao mês.",
        (_, "months") => "Informe entre 1 e 360 parcelas.",
        (_, "amount") => "Informe um valor maior que zero e dentro do limite do sistema.",
        (_, "overflow") => "Valores grandes demais para este cálculo. Reduza o valor ou o prazo.",
        _ => "Valor inválido.",
    };
    field_error(error.field, message)
}

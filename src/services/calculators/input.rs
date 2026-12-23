//! The calculators' inputs as a person types them, and the pt-BR message for each one that is wrong.

use laravel::time::civil::Date;

use super::fixed::Ratio;
use super::{CalcError, check_amount};
use crate::support::money::parse_brl_cents;
use crate::support::validation::field_error;

pub fn money(field: &'static str, value: &str) -> laravel::Result<i64> {
    let cents =
        parse_brl_cents(value).ok_or_else(|| field_error(field, "Informe um valor em reais, como 1.234,56."))?;
    check_amount(field, cents).map_err(calc_error)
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

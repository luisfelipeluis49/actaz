//! Reading the arguments of a call. They come from a model, so blanks, `null` and wrong types count as missing.

use laravel::time::ToSpan;
use laravel::time::civil::{Date, Time};

use super::*;
use crate::http::handlers::agenda::local_today;
use crate::services::agent_runtime::runner::without_citation_tokens;

pub(super) fn str_arg(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// Text that a proposal records, without the citation tokens a model copies from the results it read.
pub(super) fn plain_arg(args: &Value, key: &str) -> Option<String> {
    str_arg(args, key)
        .map(|value| without_citation_tokens(&value))
        .filter(|value| !value.is_empty())
}

/// A required text, or `message` when it is missing.
pub(super) fn required_arg(args: &Value, key: &str, message: &str) -> Result<String, ToolStop> {
    str_arg(args, key).ok_or_else(|| error_output(message).into())
}

pub(super) fn int_arg(args: &Value, key: &str) -> Option<i64> {
    args.get(key).and_then(Value::as_i64)
}

pub(super) fn bool_arg(args: &Value, key: &str, default: bool) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(default)
}

/// `limit` between 1 and `max`, or `default` when it is missing.
pub(super) fn limit_arg(args: &Value, default: i64, max: i64) -> i64 {
    int_arg(args, "limit").map_or(default, |limit| limit.clamp(1, max))
}

/// One of `allowed` in any letter case, `None` when missing, or `message` when it is something else.
pub(super) fn choice_arg(args: &Value, key: &str, allowed: &[&str], message: &str) -> Result<Option<String>, ToolStop> {
    let Some(raw) = str_arg(args, key) else {
        return Ok(None);
    };
    match allowed.iter().find(|value| value.eq_ignore_ascii_case(&raw)) {
        Some(value) => Ok(Some((*value).to_string())),
        None => Err(error_output(message).into()),
    }
}

pub(super) fn date_arg(args: &Value, key: &str) -> Result<Option<Date>, ToolStop> {
    let Some(raw) = str_arg(args, key) else {
        return Ok(None);
    };
    match raw.parse::<Date>() {
        Ok(date) => Ok(Some(date)),
        Err(_) => Err(error_output(&format!("Informe {key} no formato AAAA-MM-DD.")).into()),
    }
}

pub(super) fn time_arg(args: &Value, key: &str) -> Result<Option<Time>, ToolStop> {
    let Some(raw) = str_arg(args, key) else {
        return Ok(None);
    };
    match Time::strptime("%H:%M", &raw) {
        Ok(time) => Ok(Some(time)),
        Err(_) => Err(error_output(&format!("Informe {key} no formato HH:MM.")).into()),
    }
}

/// The local days from `from` (default today) to `to` (default `default_days` later), at most `max_days` apart.
pub(super) fn period_arg(args: &Value, default_days: i64, max_days: i64) -> Result<(Date, Date), ToolStop> {
    let from = match date_arg(args, "from")? {
        Some(date) => date,
        None => local_today()?,
    };
    let to = match date_arg(args, "to")? {
        Some(date) => date,
        None => from.saturating_add(default_days.days()),
    };
    check_period(from, to, max_days)?;
    Ok((from, to))
}

pub(super) fn check_period(from: Date, to: Date, max_days: i64) -> Result<(), ToolStop> {
    if to < from {
        return Err(error_output("A data final (to) não pode ser anterior à inicial (from).").into());
    }
    if to > from.saturating_add(max_days.days()) {
        return Err(error_output(&format!("O período pode ter no máximo {max_days} dias.")).into());
    }
    Ok(())
}

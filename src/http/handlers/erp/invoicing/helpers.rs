use serde_json::Value;

use crate::services::invoicing;

pub(super) use invoicing::field_error;

pub(super) fn value_i64(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|raw| raw.trim().parse().ok()))
}

/// A radio answer of a form; `None` when it is blank.
pub(super) fn yes_or_no(field: &str, answer: Option<&str>) -> laravel::Result<Option<bool>> {
    match answer.map(str::trim) {
        Some("sim") => Ok(Some(true)),
        Some("nao") => Ok(Some(false)),
        None | Some("") => Ok(None),
        Some(_) => Err(field_error(field, "Responda sim ou não.")),
    }
}

/// A typed percentage in basis points; `None` for an empty field.
pub(super) fn parse_optional_rate(raw: Option<&str>, field: &str) -> laravel::Result<Option<i32>> {
    let Some(raw) = raw.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    parse_percent(raw)
        .map(Some)
        .ok_or_else(|| field_error(field, "Informe uma alíquota válida (ex.: 2.00)."))
}

fn parse_percent(value: &str) -> Option<i32> {
    let value = value.trim();
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > 2
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let whole = whole.parse::<i32>().ok()?;
    let fractional_bps = match fraction.len() {
        0 => 0,
        1 => fraction.parse::<i32>().ok()?.checked_mul(10)?,
        2 => fraction.parse::<i32>().ok()?,
        _ => return None,
    };
    whole
        .checked_mul(100)?
        .checked_add(fractional_bps)
        .filter(|bps| (0..=10_000).contains(bps))
}

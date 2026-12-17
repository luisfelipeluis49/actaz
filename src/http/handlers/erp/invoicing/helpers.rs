use serde_json::Value;

pub(super) fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = laravel::validation::InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

pub(super) fn value_i64(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|raw| raw.trim().parse().ok()))
}

pub(super) fn parse_iss_retention_percent(value: &str) -> Option<i32> {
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

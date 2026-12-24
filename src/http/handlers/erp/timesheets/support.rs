use serde_json::Value;

use crate::models::{FirmUser, Profile, User};
use crate::services::crm_funnel::field_error;
use crate::services::finance;

const MAX_RATE_CENTS: i64 = 1_000_000_000_000;

pub(super) async fn require_permission(user: &User, firm_id: i64, permission: &str) -> laravel::Result<()> {
    if FirmUser::user_has_permission(user.id, firm_id, permission).await? {
        Ok(())
    } else {
        Err(laravel::abort(403))
    }
}

pub(super) async fn require_admin(user: &User, firm_id: i64) -> laravel::Result<()> {
    if is_admin(user, firm_id).await? {
        Ok(())
    } else {
        Err(laravel::abort(403))
    }
}

pub(super) async fn is_admin(user: &User, firm_id: i64) -> laravel::Result<bool> {
    let Some(member) = FirmUser::active_in_firm(user.id, firm_id).await? else {
        return Ok(false);
    };
    Ok(matches!(Profile::find(member.profile_id).await?, Some(profile) if profile.name == "Administrator"))
}

pub(super) fn raw_text(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str)
}

pub(super) fn parse_optional_id(value: Option<&Value>, field: &str) -> laravel::Result<Option<i64>> {
    let Some(value) = value else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let parsed = value
        .as_i64()
        .or_else(|| value.as_str().and_then(|id| id.parse::<i64>().ok()))
        .ok_or_else(|| field_error(field, "Identificador inválido."))?;
    Ok(Some(parsed))
}

pub(super) fn clean_required(value: Option<&str>, field: &str, max_chars: usize) -> laravel::Result<String> {
    let value = value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| field_error(field, "Informe um nome."))?;
    if value.chars().count() > max_chars {
        return Err(field_error(field, "O nome excede o limite de caracteres."));
    }
    Ok(value.to_string())
}

/// An hourly rate as people type it, in reais (`1.500,00`), in cents. Empty means that there is no rate.
pub(super) fn parse_rate_brl(value: Option<&str>, field: &str) -> laravel::Result<Option<i64>> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let cents = finance::parse_brl_cents(value)
        .ok_or_else(|| field_error(field, "Escreva um valor em reais, como 1.500,00."))?;
    if cents > MAX_RATE_CENTS {
        return Err(field_error(field, "O valor é alto demais para uma hora."));
    }
    Ok(Some(cents))
}

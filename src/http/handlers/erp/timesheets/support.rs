use laravel::db::query;
use laravel::time::civil::Date;
use serde_json::Value;

use crate::models::{FirmUser, Profile, User};
use crate::services::crm_funnel::field_error;
use crate::services::timesheets;

pub(super) async fn membership_id(user: &User, firm_id: i64) -> laravel::Result<i64> {
    query!("SELECT id FROM firm_user WHERE firm_id = {firm_id} AND user_id = {user.id} AND active = TRUE")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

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

pub(super) fn parse_date(value: Option<&str>, field: &str) -> laravel::Result<Date> {
    let value = value.ok_or_else(|| field_error(field, "Informe a data."))?;
    value
        .parse::<Date>()
        .map_err(|_| field_error(field, "Informe uma data válida."))
}

pub(super) fn parse_minutes(value: Option<&str>) -> laravel::Result<i32> {
    value
        .and_then(timesheets::parse_duration)
        .ok_or_else(|| field_error("duration", "Use minutos, 1h30 ou 1:30, entre 1 minuto e 24 horas."))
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

pub(super) fn parse_billable(value: Option<&Value>, default: bool) -> laravel::Result<bool> {
    match value {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(value)) => Ok(*value),
        Some(Value::String(value)) if value == "true" => Ok(true),
        Some(Value::String(value)) if value == "false" => Ok(false),
        Some(_) => Err(field_error("billable", "Informe se a atividade é faturável.")),
    }
}

pub(super) fn parse_description(value: Option<&str>) -> laravel::Result<String> {
    let description = value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| field_error("description", "Informe a atividade."))?;
    if description.chars().count() > 500 {
        return Err(field_error("description", "A descrição deve ter até 500 caracteres."));
    }
    Ok(description.to_string())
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

pub(super) fn parse_cents(value: Option<&str>) -> laravel::Result<Option<i64>> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let cents = value
        .parse::<i64>()
        .map_err(|_| field_error("hourly_rate_cents", "Informe o valor em centavos."))?;
    if !(0..=1_000_000_000_000).contains(&cents) {
        return Err(field_error("hourly_rate_cents", "Valor em centavos fora do limite."));
    }
    Ok(Some(cents))
}

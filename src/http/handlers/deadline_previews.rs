use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::time::civil;
use serde_json::{Value, json};

use crate::http::handlers::deadlines::{alternate_trigger, find_firm_case, stf_channel_error};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::deadline::{calendar_for, court_for};
use crate::models::{DeadlinePolicy, User};
use crate::support::deadlines::{
    CourtRef, DeadlineKind, DeadlineRequest, DoubledReason, LengthUnit, MAX_LENGTH, SubstantiveNature, TriggerKind,
};

/// Lenient query: a half-filled form yields `{ "ready": false }` instead of an error.
#[laravel::query]
pub struct DeadlinePreviewQuery {
    pub legal_case_id: Option<i64>,
    pub kind: Option<DeadlineKind>,
    pub trigger_kind: Option<TriggerKind>,
    pub trigger_date: Option<civil::Date>,
    pub length: Option<u32>,
    pub unit: Option<LengthUnit>,
    pub doubled_reason: Option<DoubledReason>,
    pub substantive_nature: Option<SubstantiveNature>,
    pub alternate_trigger_kind: Option<TriggerKind>,
    pub alternate_trigger_date: Option<civil::Date>,
    pub personal_intimation: Option<bool>,
    pub court_ref: Option<String>,
    #[default = 2]
    pub soft_offset_days: u32,
}

/// Live calculation trail for the creation form. Read-only: nothing is stored.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<DeadlinePreviewQuery>,
) -> laravel::Result<Json<Value>> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DeadlinePolicy::create, ctx.firm.id).await?;

    let (Some(case_id), Some(kind), Some(trigger_kind), Some(trigger_date), Some(length), Some(unit)) = (
        query.legal_case_id,
        query.kind,
        query.trigger_kind,
        query.trigger_date,
        query.length,
        query.unit,
    ) else {
        return Ok(Json(json!({ "ready": false })));
    };

    let legal_case = find_firm_case(&user, ctx.firm.id, case_id).await?;
    let explicit_court = query.court_ref.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if explicit_court.is_some_and(|code| CourtRef::parse(code).is_none()) {
        return Ok(Json(json!({
            "ready": true,
            "error": "Informe o tribunal no formato J.TR do número CNJ (ex.: 8.26 para o TJSP).",
        })));
    }
    if length == 0 || length > MAX_LENGTH || query.soft_offset_days > 30 {
        return Ok(Json(
            json!({ "ready": true, "error": "Revise a duração e a antecedência do prazo interno." }),
        ));
    }

    let court = court_for(explicit_court, &legal_case);
    let alternate_trigger = match alternate_trigger(query.alternate_trigger_kind, query.alternate_trigger_date) {
        Ok(alternate) => alternate,
        Err((_, message)) => return Ok(Json(json!({ "ready": true, "error": message }))),
    };
    if let Some(message) = stf_channel_error(
        &court,
        trigger_kind,
        alternate_trigger,
        query.personal_intimation.unwrap_or(false),
    ) {
        return Ok(Json(
            json!({ "ready": true, "court_ref": court.code(), "error": message }),
        ));
    }
    let request = DeadlineRequest {
        kind,
        trigger_kind,
        trigger_date,
        length,
        unit,
        doubled_reason: query.doubled_reason,
        substantive_nature: query.substantive_nature,
        court: court.clone(),
        soft_offset_days: query.soft_offset_days,
        alternate_trigger,
    };

    let calendar = calendar_for(ctx.firm.id, &request).await?;
    let response = match calendar.calculate(&request) {
        Ok(calculation) => json!({
            "ready": true,
            "court_ref": court.code(),
            "calculation": calculation,
        }),
        Err(error) => json!({ "ready": true, "error": error.to_string() }),
    };

    Ok(Json(response))
}

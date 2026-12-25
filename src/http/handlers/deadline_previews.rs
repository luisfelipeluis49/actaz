use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::time::civil;
use serde_json::{Value, json};

use crate::http::handlers::deadlines::{alternate_trigger, find_firm_case, stf_channel_error};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::case_court::{UNREADABLE_COURT, court_of_form};
use crate::models::deadline::calendar_for;
use crate::models::deadline_acts::{Act, acts_of};
use crate::models::deadline_kind_check::warn_kind_against_area;
use crate::models::{Deadline, DeadlinePolicy, LegalCase, Publication, User};
use crate::support::deadlines::{
    AlternateTrigger, CourtRef, DeadlineKind, DeadlineRequest, DoubledReason, LengthUnit, MAX_LENGTH, RecessRule,
    SubstantiveNature, TriggerKind,
};
use crate::support::legal_notes::shown_calculation;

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
    pub recess_rule: Option<RecessRule>,
    pub personal_intimation: Option<bool>,
    pub case_place: Option<String>,
    pub court_ref: Option<String>,
    /// The publication the deadline will come from.
    pub publication_id: Option<i64>,
    /// The deadline being corrected.
    pub deadline_id: Option<i64>,
    #[default = 2]
    pub soft_offset_days: u32,
}

type RequiredFields = (i64, DeadlineKind, TriggerKind, civil::Date, u32, LengthUnit);

/// The fields without which no calculation is possible.
fn required_fields(query: &DeadlinePreviewQuery) -> Option<RequiredFields> {
    Some((
        query.legal_case_id?,
        query.kind?,
        query.trigger_kind?,
        query.trigger_date?,
        query.length?,
        query.unit?,
    ))
}

fn form_rejection(explicit_court: Option<&str>, length: u32, soft_offset_days: u32) -> Option<Json<Value>> {
    if explicit_court.is_some_and(|code| CourtRef::parse(code).is_none()) {
        return Some(Json(json!({
            "ready": true,
            "error": "Informe o tribunal no formato J.TR do número CNJ (ex.: 8.26 para o TJSP).",
        })));
    }
    if length == 0 || length > MAX_LENGTH || soft_offset_days > 30 {
        return Some(Json(
            json!({ "ready": true, "error": "Revise a duração e a antecedência do prazo interno." }),
        ));
    }
    None
}

/// The alternate trigger of the form, or the response that rejects it (invalid pair, or the STF channel rule).
fn checked_alternate(
    query: &DeadlinePreviewQuery,
    court: &CourtRef,
    trigger_kind: TriggerKind,
) -> Result<Option<AlternateTrigger>, Json<Value>> {
    let alternate = alternate_trigger(query.alternate_trigger_kind, query.alternate_trigger_date)
        .map_err(|(_, message)| Json(json!({ "ready": true, "error": message })))?;
    match stf_channel_error(
        court,
        trigger_kind,
        alternate,
        query.personal_intimation.unwrap_or(false),
    ) {
        Some(message) => Err(Json(
            json!({ "ready": true, "court_ref": court.code(), "error": message }),
        )),
        None => Ok(alternate),
    }
}

/// The acts behind the deadline of the form. A publication and a deadline of another case tell nothing about this one.
async fn acts(query: &DeadlinePreviewQuery, legal_case: &LegalCase) -> laravel::Result<Vec<Act>> {
    let (firm_id, case_id) = (legal_case.firm_id, legal_case.id);
    if let Some(id) = query.publication_id {
        let of_case = Publication::firm_id.eq(firm_id) & Publication::legal_case_id.eq(case_id);
        let found = Publication::query()
            .filter(of_case & Publication::id.eq(id))
            .first()
            .await?;
        return Ok(found.iter().map(Act::of_publication).collect());
    }
    let Some(id) = query.deadline_id else {
        return Ok(Vec::new());
    };
    let of_case = Deadline::firm_id.eq(firm_id) & Deadline::legal_case_id.eq(case_id);
    if !Deadline::query().filter(of_case & Deadline::id.eq(id)).exists().await? {
        return Ok(Vec::new());
    }
    acts_of(firm_id, id).await
}

async fn calculation_response(
    legal_case: &LegalCase,
    request: &DeadlineRequest,
    acts: &[Act],
) -> laravel::Result<Json<Value>> {
    let calendar = calendar_for(legal_case.firm_id, request).await?;
    let counted = calendar.calculate(request).map(|mut calculation| {
        warn_kind_against_area(&mut calculation, request, legal_case, acts);
        calculation
    });
    let response = match counted {
        Ok(calculation) => json!({
            "ready": true,
            "court_ref": request.court.code(),
            "calculation": shown_calculation(serde_json::to_value(calculation)?),
        }),
        Err(error) => json!({ "ready": true, "error": error.to_string() }),
    };
    Ok(Json(response))
}

/// `None` when the court would come from a number that no key opens (#519).
/// The preview says it in words, as the form does.
async fn preview_court(
    explicit_court: Option<&str>,
    query: &DeadlinePreviewQuery,
    legal_case: &LegalCase,
) -> laravel::Result<Option<CourtRef>> {
    match court_of_form(explicit_court, query.case_place.as_deref(), legal_case).await {
        Err(_) if explicit_court.is_none() && legal_case.has_unreadable_text() => Ok(None),
        court => court.map(Some),
    }
}

/// Live calculation trail for the creation form. Read-only: nothing is stored.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<DeadlinePreviewQuery>,
) -> laravel::Result<Json<Value>> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DeadlinePolicy::create, ctx.firm.id).await?;

    let Some((case_id, kind, trigger_kind, trigger_date, length, unit)) = required_fields(&query) else {
        return Ok(Json(json!({ "ready": false })));
    };

    let legal_case = find_firm_case(&user, ctx.firm.id, case_id).await?;
    let explicit_court = query.court_ref.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(rejection) = form_rejection(explicit_court, length, query.soft_offset_days) {
        return Ok(rejection);
    }

    let Some(court) = preview_court(explicit_court, &query, &legal_case).await? else {
        return Ok(Json(json!({ "ready": true, "error": UNREADABLE_COURT })));
    };
    let alternate_trigger = match checked_alternate(&query, &court, trigger_kind) {
        Ok(alternate) => alternate,
        Err(rejection) => return Ok(rejection),
    };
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
        recess: query.recess_rule.filter(|_| kind == DeadlineKind::Criminal),
    };

    calculation_response(&legal_case, &request, &acts(&query, &legal_case).await?).await
}

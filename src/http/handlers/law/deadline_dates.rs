//! "Alterar data" (#519): the date of a decision in the place of the counted one, with its ground and the reason.

use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::time::civil;
use laravel::validation::InvalidInput;
use serde_json::{Value, json};

use super::deadline_corrections::ChangeReasonInput;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::deadline_workflow::find_visible;
use crate::models::{Deadline, DeadlinePolicy, LegalCase, User};
use crate::services::deadline_changes::{Seen, hand_calculation, set_date};
use crate::support::deadlines::{HandBasis, HandDate};
use crate::support::legal_notes::shown_calculation;

#[laravel::input]
#[validate(authenticated)]
pub struct HandDateInput {
    #[validate(required.message("Informe a nova data."))]
    pub fatal_deadline: civil::Date,
    #[validate(required.message("Escolha o fundamento."))]
    pub basis: HandBasis,
    #[validate(
        required.message("Informe a antecedência do prazo interno."),
        min_value(0).message("A antecedência não pode ser negativa."),
        max_value(30).message("A antecedência deve ser de no máximo 30 dias úteis.")
    )]
    pub soft_offset_days: u32,
}

/// Lenient, like the preview of "Novo prazo": a half-filled form gives `{ "ready": false }`.
#[laravel::query]
pub struct HandDateQuery {
    pub fatal_deadline: Option<civil::Date>,
    pub basis: Option<HandBasis>,
    pub soft_offset_days: Option<u32>,
}

/// What the new date would give: its internal date and its warnings. Nothing is stored.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params(deadline_id): Params<i64>,
    Query(query): Query<HandDateQuery>,
) -> laravel::Result<Json<Value>> {
    let (deadline, legal_case) = authorized(&user, deadline_id).await?;
    let (Some(fatal), Some(basis)) = (query.fatal_deadline, query.basis) else {
        return Ok(Json(json!({ "ready": false })));
    };
    let hand = HandDate {
        fatal,
        basis,
        soft_offset_days: query.soft_offset_days.unwrap_or(0).min(30),
    };
    let response = match hand_calculation(&deadline, &legal_case, hand).await {
        Ok(calculation) => json!({
            "ready": true,
            "calculation": shown_calculation(serde_json::to_value(calculation)?),
        }),
        Err(error) => json!({ "ready": true, "error": first_message(error)? }),
    };
    Ok(Json(response))
}

/// The words of a refusal; any other failure stays a failure.
fn first_message(error: laravel::Error) -> laravel::Result<String> {
    let message = error
        .downcast_ref::<InvalidInput>()
        .and_then(|refused| refused.errors().values().flatten().next().cloned());
    message.ok_or(error)
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(deadline_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (deadline, legal_case) = authorized(&user, deadline_id).await?;
    let input = request.validate::<HandDateInput>().await?;
    let change = request.validate::<ChangeReasonInput>().await?;

    let hand = HandDate {
        fatal: input.fatal_deadline,
        basis: input.basis,
        soft_offset_days: input.soft_offset_days,
    };
    let seen = Seen {
        deadline_id: deadline.id,
        fatal_deadline: change.current_fatal_deadline,
    };
    let deadline = Box::pin(set_date(&legal_case, &user, seen, hand, change.reason.trim())).await?;

    Ok(Redirect::to(format!("/erp/juridico/prazos/{}", deadline.id)).with("status", "Data do prazo alterada."))
}

async fn authorized(user: &User, deadline_id: i64) -> laravel::Result<(Deadline, LegalCase)> {
    let ctx = FirmContext::resolve_for_user(user).await?;
    let (deadline, legal_case) = find_visible(user, ctx.firm.id, deadline_id).await?;
    user.authorize(DeadlinePolicy::change, &deadline).await?;
    Ok((deadline, legal_case))
}

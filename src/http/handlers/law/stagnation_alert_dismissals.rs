//! Dismissing a stagnation alert (#31), with a required reason and an optional snooze date.

use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use laravel::time::civil;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::stagnation_alert::{STATUS_DISMISSED, SUBJECT_TYPE};
use crate::models::{StagnationAlert, StagnationAlertPolicy, User, record_activity};
use crate::services::stagnation::{days_between, sao_paulo_date};

/// Longest snooze, in days from today.
const MAX_SNOOZE_DAYS: i64 = 730;

#[laravel::input]
#[validate(authenticated)]
pub struct DismissalInput {
    #[validate(
        required.message("Informe o motivo do descarte."),
        max_length(1000).message("Use no máximo :max caracteres.")
    )]
    pub reason: String,
    #[validate(date.message("Informe uma data válida."))]
    pub dismissed_until: Option<civil::Date>,
}

fn validate_return_date(until: civil::Date) -> laravel::Result<()> {
    let today = sao_paulo_date(laravel::now().timestamp())?;
    let days = days_between(today, until);
    if days <= 0 {
        return Err(invalid(
            "dismissed_until",
            "A data de retorno deve ser posterior a hoje.",
        ));
    }
    if days > MAX_SNOOZE_DAYS {
        return Err(invalid(
            "dismissed_until",
            "A data de retorno deve estar em até 730 dias.",
        ));
    }
    Ok(())
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<DismissalInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut alert = StagnationAlert::find_visible(user.id, ctx.firm.id, id).await?;
    user.authorize(StagnationAlertPolicy::dismiss, &alert).await?;

    if !alert.is_open() {
        return Err(invalid("reason", "Este alerta já foi descartado ou resolvido."));
    }
    if let Some(until) = input.dismissed_until {
        validate_return_date(until)?;
    }

    update!(alert {
        status: STATUS_DISMISSED,
        dismissed_by_id: Some(user.id),
        dismissed_reason: Some(input.reason.trim().to_string()),
        dismissed_until: input.dismissed_until,
        dismissed_at: Some(laravel::now().timestamp()),
    })
    .await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "stagnation_alert.dismissed",
        Some(SUBJECT_TYPE),
        Some(alert.id),
        json!({ "legal_case_id": alert.legal_case_id, "dismissed_until": alert.dismissed_until }),
    )
    .await?;

    Ok(Redirect::back().with("status", "Alerta descartado."))
}

fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

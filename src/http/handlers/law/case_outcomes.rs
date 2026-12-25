//! Case outcome (#71, #186, ADR 0071): the result of a case from the firm's client's side, set from the case page by a
//! member who may edit the case. The form carries the `revision` it was rendered with; the row is locked first and a
//! mismatch is a 409, so two tabs cannot overwrite each other. Activity records field names only, never values.

use laravel::auth::Authenticated;
use laravel::db::{self, query};
use laravel::prelude::*;
use laravel::time::civil;
use serde_json::json;

use super::case_stall_periods::NotInFutureRule;
use super::cases::BrlAmountRule;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{LegalCase, LegalCasePolicy, User, record_activity};
use crate::services::crm_funnel::field_error;
use crate::support::money::parse_brl_cents;

/// Logged when the outcome changes: the field names, never the values.
pub const UPDATED_ACTION: &str = "legal_case.outcome_updated";

const STALE: &str = "O desfecho deste processo foi alterado em outra aba. Recarregue a página e tente novamente.";

#[laravel::input]
#[validate(authenticated)]
pub struct OutcomeInput {
    /// The `revision` the form was rendered with.
    #[validate(required.message("Recarregue a página e tente novamente."))]
    pub revision: Option<i64>,
    /// Blank clears the outcome (and its date and amount).
    #[validate(
        one_of([
            "procedente",
            "parcialmente_procedente",
            "improcedente",
            "acordo",
            "desistencia",
            "extinto_sem_merito",
            "outro"
        ])
        .message("Escolha um desfecho válido.")
    )]
    pub outcome: Option<String>,
    #[validate(date.message("Informe uma data válida."), NotInFutureRule)]
    pub outcome_at: Option<civil::Date>,
    #[validate(BrlAmountRule)]
    pub outcome_amount: Option<String>,
}

#[derive(db::FromRow)]
struct Locked {
    revision: i64,
    outcome: Option<String>,
    outcome_at: Option<civil::Date>,
    outcome_amount_cents: Option<i64>,
}

/// The date and amount that go with a chosen outcome (none when the outcome is cleared).
fn outcome_details(input: &OutcomeInput, has_outcome: bool) -> laravel::Result<(Option<civil::Date>, Option<i64>)> {
    if !has_outcome {
        return Ok((None, None));
    }
    let at = input
        .outcome_at
        .ok_or_else(|| field_error("outcome_at", "Informe a data do desfecho."))?;
    let text = input.outcome_amount.as_deref().map(str::trim).filter(|v| !v.is_empty());
    let cents = match text {
        None => None,
        Some(text) => Some(
            parse_brl_cents(text)
                .ok_or_else(|| field_error("outcome_amount", "Informe o valor em reais, por exemplo 1.234,56."))?,
        ),
    };
    Ok((Some(at), cents))
}

struct OutcomeChange<'a> {
    firm_id: i64,
    user_id: i64,
    case_id: i64,
    expected: i64,
    outcome: Option<&'a str>,
    outcome_at: Option<civil::Date>,
    amount_cents: Option<i64>,
}

async fn save_outcome(change: &OutcomeChange<'_>) -> laravel::Result<()> {
    // Lock first, then compare: the check and the write see the same row.
    let locked = query!(
        "SELECT revision, outcome, outcome_at, outcome_amount_cents FROM legal_cases
         WHERE firm_id = {change.firm_id} AND id = {change.case_id} FOR UPDATE"
    )
    .select_as::<Locked>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))?;
    if locked.revision != change.expected {
        return Err(laravel::abort_with(409, STALE));
    }
    let changed = changed_outcome_fields(&locked, change);
    if changed.is_empty() {
        return Ok(());
    }
    query!(
        "UPDATE legal_cases
         SET outcome = {change.outcome}, outcome_at = {change.outcome_at}, outcome_amount_cents = {change.amount_cents},
             revision = revision + 1, updated_at = now()
         WHERE firm_id = {change.firm_id} AND id = {change.case_id}"
    )
    .update()
    .await?;
    let details = json!({ "fields": changed });
    let user_id = Some(change.user_id);
    record_activity(
        Some(change.firm_id),
        user_id,
        UPDATED_ACTION,
        Some("LegalCase"),
        Some(change.case_id),
        details,
    )
    .await?;
    Ok(())
}

fn changed_outcome_fields(locked: &Locked, change: &OutcomeChange<'_>) -> Vec<&'static str> {
    let mut changed = Vec::new();
    if locked.outcome.as_deref() != change.outcome {
        changed.push("outcome");
    }
    if locked.outcome_at != change.outcome_at {
        changed.push("outcome_at");
    }
    if locked.outcome_amount_cents != change.amount_cents {
        changed.push("outcome_amount_cents");
    }
    changed
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<OutcomeInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    // 404 for a missing, foreign or invisible (sealed, confidential) case; 403 for a viewer who may not edit.
    let legal_case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;

    let expected = input
        .revision
        .ok_or_else(|| field_error("revision", "Recarregue a página e tente novamente."))?;
    let outcome = input
        .outcome
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let (outcome_at, amount_cents) = outcome_details(&input, outcome.is_some())?;
    let change = OutcomeChange {
        firm_id,
        user_id: user.id,
        case_id,
        expected,
        outcome,
        outcome_at,
        amount_cents,
    };
    Box::pin(db::transaction(async |_| save_outcome(&change).await)).await?;

    Ok(Redirect::to(format!("/erp/juridico/cases/{case_id}")).with("status", "Desfecho do processo salvo."))
}

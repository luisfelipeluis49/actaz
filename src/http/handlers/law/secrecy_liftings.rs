//! Lifting the secrecy of a sealed case (#105, #81 F6). `docs/domain/sealed-cases.md`.
//!
//! Two steps. Recording the lifting (`store`) saves the date and the court's decision and keeps the case sealed:
//! nobody outside the allow-list sees it yet. Releasing it (`law::case_releases::store`) is a separate, explicit
//! confirmation: "Deseja liberar este processo para todo o escritório?".

use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use laravel::time::civil;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{LegalCase, LegalCasePolicy, User, record_activity};
use crate::services::retention;

#[laravel::input]
#[validate(authenticated)]
pub struct SecrecyLiftInput {
    #[validate(
        required.message("Informe a data da decisão que levantou o sigilo."),
        date.message("Informe uma data válida.")
    )]
    pub lifted_on: civil::Date,
    #[validate(
        required.message("Informe a decisão que levantou o sigilo."),
        max_length(2000).message("Use no máximo :max caracteres.")
    )]
    pub decision: String,
}

fn ensure_not_future(lifted_on: civil::Date) -> laravel::Result<()> {
    if lifted_on > retention::today()? {
        let mut errors = InvalidInput::new();
        errors.add(
            "lifted_on".to_string(),
            "A data da decisão não pode ser futura.".to_string(),
        );
        return Err(errors.into());
    }
    Ok(())
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<SecrecyLiftInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    if !legal_case.is_sealed {
        return Err(laravel::abort(404));
    }
    user.authorize(LegalCasePolicy::lift_secrecy, &legal_case).await?;
    ensure_not_future(input.lifted_on)?;

    update!(legal_case {
        secrecy_lifted_on: Some(input.lifted_on),
        secrecy_lifted_by_user_id: Some(user.id),
        secrecy_lift_decision: Some(input.decision),
    })
    .await?;

    // The decision text is sealed data until the release: only the date is logged.
    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "legal_case.secrecy_lifted",
        Some("LegalCase"),
        Some(legal_case.id),
        json!({ "lifted_on": input.lifted_on.to_string() }),
    )
    .await?;

    Ok(Redirect::back().with(
        "status",
        "Levantamento do sigilo registrado. O processo continua restrito até ser liberado para o escritório.",
    ))
}

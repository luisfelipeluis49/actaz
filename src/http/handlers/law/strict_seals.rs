//! Sigilo estrito of a sealed case (#99, ADR 0017): only its allow-list sees it, partners included.
//! `docs/domain/sealed-cases.md`.

use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{LegalCase, LegalCasePolicy, User, record_activity};

#[laravel::input]
#[validate(authenticated)]
pub struct StrictSealInput {
    /// `true` turns strict secrecy on, `false` turns it off.
    #[serde(default)]
    pub strict: bool,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<StrictSealInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    // Only a sealed case can be strict: an unsealed one has no such setting, so it is a 404 like the allow-list.
    if !legal_case.is_sealed {
        return Err(laravel::abort(404));
    }
    user.authorize(LegalCasePolicy::manage_strict_seal, &legal_case).await?;

    if legal_case.strict_seal == input.strict {
        return Ok(Redirect::back());
    }
    update!(legal_case {
        strict_seal: input.strict
    })
    .await?;
    log_strict_seal(ctx.firm.id, user.id, legal_case.id, input.strict).await?;

    let status = if input.strict {
        "Sigilo estrito ativado: só os membros autorizados veem este processo."
    } else {
        "Sigilo estrito desativado."
    };
    Ok(Redirect::back().with("status", status))
}

/// Logs `legal_case.strict_seal_enabled` / `legal_case.strict_seal_disabled` with ids only.
pub async fn log_strict_seal(firm_id: i64, user_id: i64, case_id: i64, enabled: bool) -> laravel::Result<()> {
    let action = if enabled {
        "legal_case.strict_seal_enabled"
    } else {
        "legal_case.strict_seal_disabled"
    };
    record_activity(
        Some(firm_id),
        Some(user_id),
        action,
        Some("LegalCase"),
        Some(case_id),
        json!({}),
    )
    .await?;
    Ok(())
}

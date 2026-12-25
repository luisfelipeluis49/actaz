//! Releasing a case whose secrecy was lifted to the whole firm (#105, #81 F6). `docs/domain/sealed-cases.md`.
//!
//! Only after the lifting was recorded (`law::secrecy_liftings`) and the user confirmed "Deseja liberar este
//! processo para todo o escritório?". The case is unsealed through `LegalCase::unseal`: its text goes back to
//! the plain columns, its publications and filing proofs are decrypted, the allow-list rows are kept (so sealing
//! again restores them), and the lifting's decision stays encrypted.

use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::legal_case::UNREADABLE_CASE;
use crate::models::{LegalCase, LegalCasePolicy, User, record_activity};

#[laravel::input]
#[validate(authenticated)]
pub struct ReleaseInput {
    #[serde(default)]
    #[validate(accepted.message("Confirme que deseja liberar este processo para todo o escritório."))]
    pub confirm: bool,
}

/// When another member can manage seals, whoever lifted the secrecy may not also release the case.
async fn enforce_separate_decider(ctx: &FirmContext, user: &User, legal_case: &LegalCase) -> laravel::Result<()> {
    let has_other_seal_manager = laravel::db::query!(
        "SELECT 1 FROM firm_user fu
         JOIN profile_permission pp ON pp.profile_id = fu.profile_id
         JOIN permissions p ON p.id = pp.permission_id
         WHERE fu.firm_id = {ctx.firm.id} AND fu.user_id <> {user.id}
           AND fu.active = true AND fu.status = 'ativo' AND fu.removed_at IS NULL
           AND p.key = 'law.cases.sealed.manage'
         LIMIT 1"
    )
    .scalar::<i32>()
    .await?
    .is_some();
    if !has_other_seal_manager {
        return Ok(());
    }
    crate::services::sod::enforce(
        ctx.firm.id,
        user.id,
        legal_case.secrecy_lifted_by_user_id,
        crate::services::sod::SodRule::SecrecyLiftDecide,
        "LegalCase",
        legal_case.id,
    )
    .await
}

async fn record_release(ctx: &FirmContext, user: &User, legal_case: &LegalCase) -> laravel::Result<()> {
    for action in ["legal_case.unsealed", "legal_case.released"] {
        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            action,
            Some("LegalCase"),
            Some(legal_case.id),
            json!({}),
        )
        .await?;
    }
    Ok(())
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(_input): Valid<ReleaseInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    if !legal_case.is_sealed {
        return Err(laravel::abort(404));
    }
    user.authorize(LegalCasePolicy::lift_secrecy, &legal_case).await?;
    // The lifting (date and decision) comes first.
    if legal_case.secrecy_lifted_on.is_none() {
        return Err(laravel::abort(409));
    }
    enforce_separate_decider(&ctx, &user, &legal_case).await?;

    // Released without its text, the case would lose the ciphertext for good.
    if legal_case.has_unreadable_text() {
        let mut errors = InvalidInput::new();
        errors.add("confirm", UNREADABLE_CASE);
        return Err(errors.into());
    }

    let was_strict = legal_case.strict_seal;
    legal_case.unseal().await?;

    record_release(&ctx, &user, &legal_case).await?;
    if was_strict {
        super::strict_seals::log_strict_seal(ctx.firm.id, user.id, legal_case.id, false).await?;
    }

    Ok(Redirect::back().with("status", "Processo liberado para todo o escritório."))
}

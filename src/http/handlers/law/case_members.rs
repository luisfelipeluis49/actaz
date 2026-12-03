//! The allow-list of a sealed case (Art. 189 §1 CPC, #28). `docs/domain/sealed-cases.md`.

use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{CaseMember, CaseMemberPolicy, FirmUser, LegalCase, User, record_activity};

#[laravel::input]
#[validate(authenticated)]
pub struct CaseMemberInput {
    #[validate(required.message("Selecione um membro do escritório."))]
    pub user_id: i64,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<CaseMemberInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = sealed_case(&user, ctx.firm.id, case_id).await?;
    user.authorize(CaseMemberPolicy::manage, &legal_case).await?;

    if FirmUser::active_in_firm(input.user_id, ctx.firm.id).await?.is_none() {
        return Err(field_error("user_id", "Selecione um membro ativo do escritório."));
    }
    CaseMember::add(ctx.firm.id, legal_case.id, input.user_id, Some(user.id)).await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "legal_case.member_added",
        Some("LegalCase"),
        Some(legal_case.id),
        json!({ "user_id": input.user_id }),
    )
    .await?;

    Ok(Redirect::back().with("status", "Acesso ao processo sigiloso concedido."))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params((case_id, member_user_id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = sealed_case(&user, ctx.firm.id, case_id).await?;
    user.authorize(CaseMemberPolicy::manage, &legal_case).await?;

    let members = CaseMember::for_case(legal_case.id).await?;
    let Some(member) = members.iter().find(|m| m.user_id == member_user_id).cloned() else {
        return Err(laravel::abort(404));
    };
    // Removing the last member would leave a case nobody can open...
    if members.len() <= 1 {
        return Err(field_error(
            "user_id",
            "O processo sigiloso precisa de pelo menos um membro autorizado.",
        ));
    }
    member.delete().await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "legal_case.member_removed",
        Some("LegalCase"),
        Some(legal_case.id),
        json!({ "user_id": member_user_id }),
    )
    .await?;

    Ok(Redirect::back().with("status", "Acesso ao processo sigiloso removido."))
}

/// A sealed case the user may see; an unsealed case has no allow-list to manage, so it is a 404 too.
async fn sealed_case(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<LegalCase> {
    let legal_case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
    if !legal_case.is_sealed {
        return Err(laravel::abort(404));
    }
    Ok(legal_case)
}

fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field.to_string(), message.to_string());
    errors.into()
}

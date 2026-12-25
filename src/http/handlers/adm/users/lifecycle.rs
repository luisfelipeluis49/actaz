use laravel::auth::Authenticated;
use laravel::http::Request;
use laravel::prelude::*;

use super::ensure_firm_member;
use crate::http::links::firm_address;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FirmUserPolicy, Profile, User};
use crate::services::sod::{self, SodRule};
use crate::services::user_lifecycle;

#[laravel::input]
#[validate(authenticated)]
pub struct InviteMemberInput {
    #[validate(required, max_length(255))]
    pub name: String,
    #[validate(required, email, max_length(255))]
    pub email: String,
    #[validate(required, exists(Profile::id))]
    pub profile_id: i64,
    pub supervision_kind: Option<String>,
    pub supervisor_membership_id: Option<i64>,
}

pub async fn invite(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;
    let origin = firm_address(&request, &ctx.firm);
    let input: InviteMemberInput = request.validate().await?;

    user_lifecycle::invite_member(user_lifecycle::InviteParams {
        firm: &ctx.firm,
        actor_user_id: Some(user.id),
        name: &input.name,
        email: &input.email,
        profile_id: input.profile_id,
        supervision_kind: input.supervision_kind.as_deref(),
        supervisor_membership_id: input.supervisor_membership_id,
        base_origin: &origin,
    })
    .await?;

    Ok(Redirect::to("/adm/users").with("status", "Convite enviado com sucesso."))
}

#[laravel::input]
#[validate(authenticated)]
pub struct RevisionInput {
    pub revision: i64,
}

pub async fn resend_invite(
    Authenticated(user): Authenticated<User>,
    Params(member_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;
    ensure_firm_member(ctx.firm.id, member_id).await?;
    let origin = firm_address(&request, &ctx.firm);
    let input: RevisionInput = request.validate().await?;

    user_lifecycle::resend_invite(&ctx.firm, user.id, member_id, input.revision, &origin).await?;

    Ok(Redirect::to("/adm/users").with("status", "Convite reenviado com sucesso."))
}

pub async fn cancel_invite(
    Authenticated(user): Authenticated<User>,
    Params(member_id): Params<i64>,
    Valid(input): Valid<RevisionInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;
    ensure_firm_member(ctx.firm.id, member_id).await?;

    user_lifecycle::cancel_invite(ctx.firm.id, Some(user.id), member_id, input.revision).await?;

    Ok(Redirect::to("/adm/users").with("status", "Convite cancelado."))
}

#[laravel::input]
#[validate(authenticated)]
pub struct SuspendMemberInput {
    pub revision: i64,
    #[validate(required, max_length(500))]
    pub reason: String,
}

pub async fn suspend(
    Authenticated(user): Authenticated<User>,
    Params(member_id): Params<i64>,
    Valid(input): Valid<SuspendMemberInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;

    user_lifecycle::suspend_member(ctx.firm.id, user.id, member_id, input.revision, &input.reason).await?;

    Ok(Redirect::to("/adm/users").with(
        "status",
        "Membro suspenso. Sessões e tokens de acesso foram revogados imediatamente.",
    ))
}

pub async fn reactivate(
    Authenticated(user): Authenticated<User>,
    Params(member_id): Params<i64>,
    Valid(input): Valid<RevisionInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;

    user_lifecycle::reactivate_member(ctx.firm.id, user.id, member_id, input.revision).await?;

    Ok(Redirect::to("/adm/users").with("status", "Membro reativado. O acesso foi restaurado para novos logins."))
}

#[laravel::input]
#[validate(authenticated)]
pub struct RelaxSodInput {
    #[validate(required, max_length(64))]
    pub rule_key: String,
    #[validate(required, max_length(1000))]
    pub justification: String,
}

pub async fn relax_sod(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<RelaxSodInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;
    let rule = SodRule::from_key(&input.rule_key).ok_or_else(|| laravel::abort(404))?;

    sod::relax_rule(ctx.firm.id, user.id, rule, &input.justification).await?;

    Ok(Redirect::to("/adm/users").with("status", "Regra de segregação de funções flexibilizada."))
}

pub async fn restore_sod(
    Authenticated(user): Authenticated<User>,
    Params(rule_key): Params<String>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;
    let rule = SodRule::from_key(&rule_key).ok_or_else(|| laravel::abort(404))?;

    sod::restore_rule(ctx.firm.id, user.id, rule).await?;

    Ok(Redirect::to("/adm/users").with("status", "Regra de segregação de funções restaurada."))
}

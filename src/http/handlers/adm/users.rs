use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::json;

use crate::events::UserProfileUpdated;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FirmUser, FirmUserPolicy, MemberOabRegistration, Profile, User, record_activity};
use crate::services::member_removal;
use crate::support::i18n;
use crate::support::oab::OAB_SECTIONS;

#[derive(Serialize)]
struct FirmMemberRow {
    id: i64,
    user_id: i64,
    name: String,
    email: String,
    profile_id: i64,
    profile_label: String,
    active: bool,
    /// Removed from the firm (#105): a soft delete; the name and e-mail may already be a pseudonym.
    removed: bool,
    oab_registrations: Vec<OabRegistrationRow>,
}

#[derive(Serialize)]
struct OabRegistrationRow {
    id: i64,
    number: String,
    state: String,
    kind: String,
    active: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateMemberProfileInput {
    #[validate(required, exists(Profile::id))]
    pub profile_id: i64,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;

    let memberships = FirmUser::query()
        .filter(FirmUser::firm_id.eq(ctx.firm.id))
        .order_by(FirmUser::id.asc())
        .get()
        .await?;

    let profiles = Profile::query().order_by(Profile::id.asc()).get().await?;
    let registrations = MemberOabRegistration::query()
        .filter(MemberOabRegistration::firm_id.eq(ctx.firm.id))
        .order_by(MemberOabRegistration::id.asc())
        .get()
        .await?;
    let mut members = Vec::with_capacity(memberships.len());

    for m in memberships {
        let member_user = User::find_or_fail(m.user_id).await?;
        let profile_label = profiles
            .iter()
            .find(|p| p.id == m.profile_id)
            .map(|p| p.label_pt.clone())
            .unwrap_or_else(|| "—".to_string());

        members.push(FirmMemberRow {
            id: m.id,
            user_id: member_user.id,
            name: member_user.name,
            email: member_user.email,
            profile_id: m.profile_id,
            profile_label,
            active: m.active,
            removed: m.removed_at.is_some(),
            oab_registrations: registrations
                .iter()
                .filter(|r| r.user_id == m.user_id)
                .map(|r| OabRegistrationRow {
                    id: r.id,
                    number: r.number.clone(),
                    state: r.state.clone(),
                    kind: r.kind.clone(),
                    active: r.active,
                })
                .collect(),
        });
    }

    Ok(inertia::render(
        "Erp/Adm/Users",
        props! {
            current_user_id => user.id,
            firm => ctx.firm,
            members => members,
            profiles => profiles,
            oab_sections => OAB_SECTIONS,
        },
    )
    .without_ssr())
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(member_id): Params<i64>,
    Valid(input): Valid<UpdateMemberProfileInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;

    let Some(mut membership) = FirmUser::query()
        .filter(FirmUser::id.eq(member_id) & FirmUser::firm_id.eq(ctx.firm.id))
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };

    update!(membership {
        profile_id: input.profile_id,
    })
    .await?;

    UserProfileUpdated {
        firm_id: ctx.firm.id,
        actor_user_id: user.id,
        target_user_id: membership.user_id,
        profile_id: input.profile_id,
    }
    .dispatch()
    .await?;

    Ok(Redirect::to("/adm/users").with("status", i18n::msg_profile_updated_pt_br()))
}

/// Removing a member (#105, ADR 0019): a soft delete with pseudonymization (`services::member_removal`). Another
/// firm's member is a 404; removing yourself or the firm's last user manager is refused.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(member_id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;

    let Some(membership) = FirmUser::query()
        .filter(FirmUser::id.eq(member_id) & FirmUser::firm_id.eq(ctx.firm.id))
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };
    if membership.removed_at.is_some() {
        return Ok(Redirect::to("/adm/users"));
    }
    if membership.user_id == user.id {
        return Err(member_error("Você não pode remover a si mesmo do escritório."));
    }
    if FirmUser::user_has_permission(membership.user_id, ctx.firm.id, USERS_MANAGE_PERMISSION).await? {
        let mut other_managers = 0;
        for other in FirmUser::query()
            .filter(FirmUser::firm_id.eq(ctx.firm.id) & FirmUser::active.eq(true) & FirmUser::id.ne(membership.id))
            .get()
            .await?
        {
            if FirmUser::user_has_permission(other.user_id, ctx.firm.id, USERS_MANAGE_PERMISSION).await? {
                other_managers += 1;
            }
        }
        if other_managers == 0 {
            return Err(member_error(
                "Não é possível remover o último administrador de usuários do escritório.",
            ));
        }
    }

    let report = member_removal::remove(&membership).await?;

    // Counts only: the removed person's name and e-mail are never logged.
    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "firm_user.removed",
        Some("User"),
        Some(membership.user_id),
        json!({
            "credentials_deleted": report.credentials_deleted,
            "allow_list_entries_removed": report.allow_list_entries_removed,
            "oab_registrations_deactivated": report.oab_registrations_deactivated,
            "views_pseudonymized": report.views_pseudonymized,
            "activity_entries_pseudonymized": report.activity_entries_pseudonymized,
            "user_pseudonymized": report.user_pseudonymized,
        }),
    )
    .await?;

    Ok(Redirect::to("/adm/users").with(
        "status",
        "Membro removido. Os dados pessoais dele nos registros foram substituídos por um pseudônimo.",
    ))
}

const USERS_MANAGE_PERMISSION: &str = "adm.users.manage";

fn member_error(message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add("member".to_string(), message.to_string());
    errors.into()
}

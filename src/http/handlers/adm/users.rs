use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use serde::Serialize;

use crate::events::UserProfileUpdated;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FirmUser, FirmUserPolicy, MemberOabRegistration, Profile, User};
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

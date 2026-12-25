use laravel::auth::Authenticated;
use laravel::db::{self, query};
use laravel::inertia::{self, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FirmUser, FirmUserPolicy, MemberOabRegistration, Profile, User};
use crate::services::member_handover::left_work_behind;
use crate::services::sod::{self, ProfileSodConflict};
use crate::services::user_lifecycle::member_error;
use crate::support::oab::OAB_SECTIONS;

mod access_review;
mod lifecycle;
mod members;
mod removal;
mod two_factor;

pub use access_review::{ConfirmAccessReviewInput, access_review, confirm_access_review, export_access_review_csv};
pub use lifecycle::{
    InviteMemberInput, RelaxSodInput, RevisionInput, SuspendMemberInput, cancel_invite, invite, reactivate, relax_sod,
    resend_invite, restore_sod, suspend,
};
pub use members::{DistributionInput, UpdateMemberProfileInput, update, update_distribution, update_practice_areas};

pub use removal::{OpenWorkView, RemoveMemberInput, destroy, hand_over_left_work, open_work};
pub use two_factor::{ResetTwoFactorInput, reset_two_factor};

#[derive(db::FromRow)]
struct MemberPracticeArea {
    firm_user_id: i64,
    practice_area: String,
}

#[derive(Serialize)]
struct FirmMemberRow {
    id: i64,
    user_id: i64,
    name: String,
    email: String,
    profile_id: i64,
    profile_label: String,
    supervision_kind: Option<String>,
    supervisor_membership_id: Option<i64>,
    active: bool,
    status: String,
    /// Removed from the firm (#105): a soft delete; the name and e-mail may already be a pseudonym.
    removed: bool,
    /// Removed, and still responsible for open work that the administrator may see (#519).
    left_work: bool,
    last_accessed_at: Option<String>,
    invited_at: Option<String>,
    invite_expires_at: Option<String>,
    suspended_at: Option<String>,
    suspension_reason: Option<String>,
    revision: i64,
    two_factor_enabled: bool,
    oab_registrations: Vec<OabRegistrationRow>,
    practice_areas: Vec<String>,
}

#[derive(Serialize)]
struct ProfileWithConflicts {
    id: i64,
    name: String,
    label_pt: String,
    description: String,
    sod_conflicts: Vec<ProfileSodConflict>,
}

#[derive(Serialize)]
struct OabRegistrationRow {
    id: i64,
    number: String,
    state: String,
    kind: String,
    active: bool,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;

    let firm_id = ctx.firm.id;
    let can_manage_distribution = FirmUserPolicy::manage_distribution(&user, firm_id).await;
    let member_areas = load_member_practice_areas(firm_id, can_manage_distribution).await?;
    let memberships = FirmUser::query()
        .filter(FirmUser::firm_id.eq(ctx.firm.id))
        .order_by(FirmUser::id.asc())
        .get()
        .await?;
    let raw_profiles = Profile::query().order_by(Profile::id.asc()).get().await?;
    let profiles = profiles_with_conflicts(&raw_profiles).await?;
    let members = firm_member_rows((firm_id, user.id), memberships, &raw_profiles, &member_areas).await?;

    let sod_rules = sod::all_rule_specs();
    let sod_overrides = sod::active_overrides(firm_id).await?;

    Ok(inertia::render(
        "Erp/Adm/Users",
        props! {
            current_user_id => user.id,
            firm => ctx.firm,
            members => members,
            profiles => profiles,
            oab_sections => OAB_SECTIONS,
            can_manage_distribution => can_manage_distribution,
            sod_rules => sod_rules,
            sod_overrides => sod_overrides,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .into_response()
    .with_header("cache-control", "private, no-store"))
}

/// Practice areas are only shown to users who can manage distribution, so others skip the query.
async fn load_member_practice_areas(
    firm_id: i64,
    can_manage_distribution: bool,
) -> laravel::Result<Vec<MemberPracticeArea>> {
    if !can_manage_distribution {
        return Ok(Vec::new());
    }
    let areas = query!("SELECT firm_user_id, practice_area FROM firm_user_practice_areas WHERE firm_id = {firm_id}")
        .select_as::<MemberPracticeArea>()
        .await?;
    Ok(areas)
}

async fn profiles_with_conflicts(raw_profiles: &[Profile]) -> laravel::Result<Vec<ProfileWithConflicts>> {
    let mut profiles = Vec::with_capacity(raw_profiles.len());
    for profile in raw_profiles {
        let sod_conflicts = sod::profile_conflicts_for_profile(profile.id).await?;
        profiles.push(ProfileWithConflicts {
            id: profile.id,
            name: profile.name.clone(),
            label_pt: profile.label_pt.clone(),
            description: profile.description.clone(),
            sod_conflicts,
        });
    }
    Ok(profiles)
}

async fn firm_member_rows(
    (firm_id, viewer_id): (i64, i64),
    memberships: Vec<FirmUser>,
    raw_profiles: &[Profile],
    member_areas: &[MemberPracticeArea],
) -> laravel::Result<Vec<FirmMemberRow>> {
    let registrations = MemberOabRegistration::query()
        .filter(MemberOabRegistration::firm_id.eq(firm_id))
        .order_by(MemberOabRegistration::id.asc())
        .get()
        .await?;
    let protected = members_with_two_factor(firm_id).await?;
    let mut members = Vec::with_capacity(memberships.len());
    for m in memberships {
        let member_user = User::find_or_fail(m.user_id).await?;
        let two_factor_enabled = protected.contains(&m.user_id);
        let left_work = m.removed_at.is_some() && left_work_behind(viewer_id, &m).await?;
        let row = firm_member_row(m, member_user, raw_profiles, member_areas, &registrations);
        members.push(FirmMemberRow {
            two_factor_enabled,
            left_work,
            ..row
        });
    }
    Ok(members)
}

async fn members_with_two_factor(firm_id: i64) -> laravel::Result<Vec<i64>> {
    query!(
        "SELECT t.user_id FROM user_two_factor t JOIN firm_user fu ON fu.user_id = t.user_id
         WHERE fu.firm_id = {firm_id} AND t.enabled_at IS NOT NULL"
    )
    .select_as::<i64>()
    .await
}

fn firm_member_row(
    m: FirmUser,
    member_user: User,
    raw_profiles: &[Profile],
    member_areas: &[MemberPracticeArea],
    registrations: &[MemberOabRegistration],
) -> FirmMemberRow {
    let profile = raw_profiles.iter().find(|p| p.id == m.profile_id);
    let profile_label = profile.map_or_else(|| "—".to_string(), |p| p.label_pt.clone());

    FirmMemberRow {
        id: m.id,
        user_id: member_user.id,
        name: member_user.name,
        email: member_user.email,
        profile_id: m.profile_id,
        profile_label,
        supervision_kind: m.supervision_kind,
        supervisor_membership_id: m.supervisor_membership_id,
        active: m.active,
        status: m.status,
        removed: m.removed_at.is_some(),
        left_work: false, // filled in by `firm_member_rows`
        last_accessed_at: m.last_accessed_at.map(|ts| ts.to_string()),
        invited_at: m.invited_at.map(|ts| ts.to_string()),
        invite_expires_at: m.invite_expires_at.map(|ts| ts.to_string()),
        suspended_at: m.suspended_at.map(|ts| ts.to_string()),
        suspension_reason: m.suspension_reason,
        revision: m.revision,
        two_factor_enabled: false,
        practice_areas: member_areas
            .iter()
            .filter(|area| area.firm_user_id == m.id)
            .map(|area| area.practice_area.clone())
            .collect(),
        oab_registrations: oab_rows_for_user(registrations, m.user_id),
    }
}

fn oab_rows_for_user(registrations: &[MemberOabRegistration], user_id: i64) -> Vec<OabRegistrationRow> {
    registrations
        .iter()
        .filter(|r| r.user_id == user_id)
        .map(|r| OabRegistrationRow {
            id: r.id,
            number: r.number.clone(),
            state: r.state.clone(),
            kind: r.kind.clone(),
            active: r.active,
        })
        .collect()
}

async fn ensure_firm_member(firm_id: i64, member_id: i64) -> laravel::Result<FirmUser> {
    FirmUser::query()
        .filter(FirmUser::id.eq(member_id) & FirmUser::firm_id.eq(firm_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

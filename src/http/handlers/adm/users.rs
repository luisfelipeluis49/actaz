use laravel::auth::Authenticated;
use laravel::db::{self, query};
use laravel::http::Request;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::json;

use crate::events::UserProfileUpdated;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::opportunity::PRACTICE_AREAS;
use crate::models::{FirmUser, FirmUserPolicy, MemberOabRegistration, Profile, User, record_activity};
use crate::services::{crm_funnel, member_removal};
use crate::support::i18n;
use crate::support::oab::OAB_SECTIONS;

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
    /// Removed from the firm (#105): a soft delete; the name and e-mail may already be a pseudonym.
    removed: bool,
    oab_registrations: Vec<OabRegistrationRow>,
    practice_areas: Vec<String>,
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
    supervision_kind: Option<String>,
    supervisor_membership_id: Option<i64>,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;

    let firm_id = ctx.firm.id;
    let can_manage_distribution = FirmUserPolicy::manage_distribution(&user, firm_id).await;
    let member_areas = if can_manage_distribution {
        query!("SELECT firm_user_id, practice_area FROM firm_user_practice_areas WHERE firm_id = {firm_id}")
            .select_as::<MemberPracticeArea>()
            .await?
    } else {
        Vec::new()
    };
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
            supervision_kind: m.supervision_kind,
            supervisor_membership_id: m.supervisor_membership_id,
            active: m.active,
            removed: m.removed_at.is_some(),
            practice_areas: member_areas
                .iter()
                .filter(|area| area.firm_user_id == m.id)
                .map(|area| area.practice_area.clone())
                .collect(),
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
            can_manage_distribution => can_manage_distribution,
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

    let firm_id = ctx.firm.id;
    db::transaction(async |tx| {
        crm_funnel::lock_funnel(tx, firm_id).await?;
        let member = tx
            .query("SELECT * FROM firm_user WHERE firm_id = $1 AND id = $2 AND removed_at IS NULL")
            .bind(firm_id)
            .bind(member_id)
            .select_one_as::<FirmUser>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let profile = Profile::find_or_fail(input.profile_id).await?;
        let supervised = profile.name == "SupervisedLawyer";
        if (supervised
            || member.supervision_kind.is_some()
            || input.supervisor_membership_id.is_some()
            || input.supervision_kind.is_some())
            && !FirmUserPolicy::manage_distribution(&user, firm_id).await
        {
            return Err(laravel::abort(403));
        }
        let kind = if supervised {
            let kind = input
                .supervision_kind
                .as_deref()
                .or(member.supervision_kind.as_deref())
                .unwrap_or("estagiario");
            if !matches!(kind, "estagiario" | "advogado_supervisionado") {
                return Err(crm_funnel::field_error(
                    "supervision_kind",
                    "Selecione um tipo de supervisão válido.",
                ));
            }
            Some(kind)
        } else {
            None
        };
        if let Some(supervisor_id) = input.supervisor_membership_id {
            let eligible = tx
                .query(
                    "SELECT id FROM firm_user WHERE firm_id = $1 AND id = $2 AND active
                AND removed_at IS NULL AND profile_name IN ('Administrator', 'AutonomousLawyer') FOR SHARE",
                )
                .bind(firm_id)
                .bind(supervisor_id)
                .scalar::<i64>()
                .await?
                .is_some();
            if !supervised || supervisor_id == member_id || !eligible {
                return Err(crm_funnel::field_error(
                    "supervisor_membership_id",
                    "Selecione um advogado supervisor ativo do escritório.",
                ));
            }
        }
        query!(
            "UPDATE firm_user SET profile_id = {input.profile_id}, supervision_kind = {kind},
            supervisor_membership_id = {input.supervisor_membership_id}, updated_at = now()
            WHERE firm_id = {firm_id} AND id = {member_id} AND removed_at IS NULL"
        )
        .update()
        .await?;
        UserProfileUpdated {
            firm_id,
            actor_user_id: user.id,
            target_user_id: member.user_id,
            profile_id: input.profile_id,
        }
        .dispatch()
        .await?;
        Ok::<_, laravel::Error>(())
    })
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

#[laravel::input]
#[validate(authenticated)]
pub struct DistributionInput {
    pub enabled: bool,
}

pub async fn update_distribution(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let firm_id = FirmContext::resolve_for_user(&user).await?.firm.id;
    user.authorize(FirmUserPolicy::manage_distribution, firm_id).await?;
    let input: DistributionInput = request.validate().await?;
    query!(
        "UPDATE firms SET crm_auto_distribution_enabled = {input.enabled}, updated_at = now()
        WHERE id = {firm_id}"
    )
    .update()
    .await?;
    Ok(Redirect::to("/adm/users").with("status", "Distribuição automática atualizada."))
}

#[laravel::input]
#[validate(authenticated)]
struct PracticeAreasInput {
    practice_areas: Vec<String>,
}

pub async fn update_practice_areas(
    Authenticated(user): Authenticated<User>,
    Params(member_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let firm_id = FirmContext::resolve_for_user(&user).await?.firm.id;
    user.authorize(FirmUserPolicy::manage_distribution, firm_id).await?;
    db::transaction(async |tx| {
        crm_funnel::lock_funnel(tx, firm_id).await?;
        tx.query("SELECT id FROM firm_user WHERE firm_id = $1 AND id = $2 AND removed_at IS NULL FOR SHARE")
            .bind(firm_id)
            .bind(member_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let input: PracticeAreasInput = request.validate().await?;
        if input.practice_areas.len() > PRACTICE_AREAS.len()
            || input
                .practice_areas
                .iter()
                .any(|area| !PRACTICE_AREAS.contains(&area.as_str()))
        {
            return Err(crm_funnel::field_error(
                "practice_areas",
                "Selecione áreas de atuação válidas.",
            ));
        }
        tx.query("DELETE FROM firm_user_practice_areas WHERE firm_id = $1 AND firm_user_id = $2")
            .bind(firm_id)
            .bind(member_id)
            .delete()
            .await?;
        for area in input.practice_areas {
            tx.query(
                "INSERT INTO firm_user_practice_areas (firm_id, firm_user_id, practice_area)
                VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
            )
            .bind(firm_id)
            .bind(member_id)
            .bind(area)
            .statement()
            .await?;
        }
        Ok(())
    })
    .await?;
    Ok(Redirect::to("/adm/users").with("status", "Áreas de atuação atualizadas."))
}

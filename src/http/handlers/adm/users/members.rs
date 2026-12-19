use laravel::auth::Authenticated;
use laravel::db::{self, query};
use laravel::http::Request;
use laravel::prelude::*;
use serde_json::json;

use super::member_error;
use crate::events::UserProfileUpdated;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::opportunity::PRACTICE_AREAS;
use crate::models::profile::MEMBER_STATUS_REMOVED;
use crate::models::{FirmUser, FirmUserPolicy, Profile, User, record_activity};
use crate::services::member_removal::RemovalReport;
use crate::services::sod::{self};
use crate::services::{crm_funnel, member_removal, user_lifecycle};
use crate::support::i18n;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateMemberProfileInput {
    #[validate(required, exists(Profile::id))]
    pub profile_id: i64,
    supervision_kind: Option<String>,
    supervisor_membership_id: Option<i64>,
    #[validate(required)]
    pub revision: i64,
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
        let member = load_active_member(tx, firm_id, member_id).await?;
        let profile = Profile::find_or_fail(input.profile_id).await?;
        let supervised = profile.name == "SupervisedLawyer";
        ensure_may_set_supervision(&user, firm_id, &member, &input, supervised).await?;
        let kind = supervision_kind(supervised, &member, &input)?;
        if let Some(supervisor_id) = input.supervisor_membership_id {
            ensure_eligible_supervisor(tx, firm_id, member_id, supervised, supervisor_id).await?;
        }
        if input.profile_id != member.profile_id {
            ensure_profile_keeps_admin(firm_id, &input, &member).await?;
        }
        save_member_profile(firm_id, member_id, &input, kind).await?;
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

    let status_message = profile_status_message(input.profile_id).await?;
    Ok(Redirect::to("/adm/users").with("status", status_message))
}

async fn load_active_member(tx: &mut db::Transaction<'_>, firm_id: i64, member_id: i64) -> laravel::Result<FirmUser> {
    let member = tx
        .query("SELECT * FROM firm_user WHERE firm_id = $1 AND id = $2 AND removed_at IS NULL")
        .bind(firm_id)
        .bind(member_id)
        .select_one_as::<FirmUser>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(member)
}

async fn ensure_may_set_supervision(
    user: &User,
    firm_id: i64,
    member: &FirmUser,
    input: &UpdateMemberProfileInput,
    supervised: bool,
) -> laravel::Result<()> {
    if (supervised
        || member.supervision_kind.is_some()
        || input.supervisor_membership_id.is_some()
        || input.supervision_kind.is_some())
        && !FirmUserPolicy::manage_distribution(user, firm_id).await
    {
        return Err(laravel::abort(403));
    }
    Ok(())
}

/// Supervised lawyers get a validated supervision kind (falling back to the stored one); others get none.
fn supervision_kind<'a>(
    supervised: bool,
    member: &'a FirmUser,
    input: &'a UpdateMemberProfileInput,
) -> laravel::Result<Option<&'a str>> {
    if !supervised {
        return Ok(None);
    }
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
    Ok(Some(kind))
}

async fn ensure_eligible_supervisor(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    member_id: i64,
    supervised: bool,
    supervisor_id: i64,
) -> laravel::Result<()> {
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
    Ok(())
}

/// Moving a member off the admin profile must not leave the firm without an active admin.
async fn ensure_profile_keeps_admin(
    firm_id: i64,
    input: &UpdateMemberProfileInput,
    member: &FirmUser,
) -> laravel::Result<()> {
    let new_profile_has_admin = query!(
        "SELECT 1 FROM profile_permission pp
         JOIN permissions p ON p.id = pp.permission_id
         WHERE pp.profile_id = {input.profile_id}
           AND p.key IN ('adm.users.manage', 'equipe.gerir')
         LIMIT 1"
    )
    .scalar::<i32>()
    .await?
    .is_some();
    if !new_profile_has_admin {
        user_lifecycle::ensure_not_last_active_admin(firm_id, member).await?;
    }
    Ok(())
}

async fn save_member_profile(
    firm_id: i64,
    member_id: i64,
    input: &UpdateMemberProfileInput,
    kind: Option<&str>,
) -> laravel::Result<()> {
    let expected_rev = input.revision;
    let updated_id = query!(
        "UPDATE firm_user SET profile_id = {input.profile_id}, supervision_kind = {kind},
        supervisor_membership_id = {input.supervisor_membership_id}, revision = revision + 1, updated_at = now()
        WHERE firm_id = {firm_id} AND id = {member_id} AND removed_at IS NULL AND revision = {expected_rev}
        RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    if updated_id.is_none() {
        return Err(member_error(
            "Os dados deste membro foram alterados em outra aba. Atualize a página e tente novamente.",
        ));
    }
    Ok(())
}

async fn profile_status_message(profile_id: i64) -> laravel::Result<String> {
    let conflicts = sod::profile_conflicts_for_profile(profile_id).await?;
    Ok(if conflicts.is_empty() {
        i18n::msg_profile_updated_pt_br().to_string()
    } else {
        let pairs: Vec<&str> = conflicts.iter().map(|c| c.title_pt).collect();
        format!(
            "{} Aviso de segregação de funções (SoD): este perfil acumula pares conflitantes ({}).",
            i18n::msg_profile_updated_pt_br(),
            pairs.join("; ")
        )
    })
}

async fn load_membership(firm_id: i64, member_id: i64) -> laravel::Result<FirmUser> {
    let Some(membership) = FirmUser::query()
        .filter(FirmUser::id.eq(member_id) & FirmUser::firm_id.eq(firm_id))
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };
    Ok(membership)
}

// Counts only: the removed person's name and e-mail are never logged.
async fn record_removal(
    user: &User,
    firm_id: i64,
    removed_user_id: i64,
    report: &RemovalReport,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(user.id),
        "firm_user.removed",
        Some("User"),
        Some(removed_user_id),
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
    Ok(())
}

/// Removing a member (#105, ADR 0019): a soft delete with pseudonymization (`services::member_removal`). Another
/// firm's member is a 404; removing yourself or the firm's last user manager is refused.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(member_id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;

    let membership = load_membership(ctx.firm.id, member_id).await?;
    if membership.removed_at.is_some() || membership.status == MEMBER_STATUS_REMOVED {
        return Ok(Redirect::to("/adm/users"));
    }
    if membership.user_id == user.id {
        return Err(member_error("Você não pode remover a si mesmo do escritório."));
    }
    user_lifecycle::ensure_not_last_active_admin(ctx.firm.id, &membership).await?;

    let report = member_removal::remove(&membership).await?;

    record_removal(&user, ctx.firm.id, membership.user_id, &report).await?;

    Ok(Redirect::to("/adm/users").with(
        "status",
        "Membro removido. Os dados pessoais dele nos registros foram substituídos por um pseudônimo.",
    ))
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

fn ensure_valid_practice_areas(input: &PracticeAreasInput) -> laravel::Result<()> {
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
    Ok(())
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
        ensure_valid_practice_areas(&input)?;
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

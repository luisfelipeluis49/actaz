use laravel::auth::Authenticated;
use laravel::db::{self, query};
use laravel::http::Request;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::json;

use crate::events::UserProfileUpdated;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::opportunity::PRACTICE_AREAS;
use crate::models::profile::MEMBER_STATUS_REMOVED;
use crate::models::{AccessReview, FirmUser, FirmUserPolicy, MemberOabRegistration, Profile, User, record_activity};
use crate::services::sod::{self, ProfileSodConflict, SodRule};
use crate::services::{crm_funnel, member_removal, user_lifecycle};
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
    status: String,
    /// Removed from the firm (#105): a soft delete; the name and e-mail may already be a pseudonym.
    removed: bool,
    last_accessed_at: Option<String>,
    invited_at: Option<String>,
    invite_expires_at: Option<String>,
    suspended_at: Option<String>,
    suspension_reason: Option<String>,
    revision: i64,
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

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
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

    let raw_profiles = Profile::query().order_by(Profile::id.asc()).get().await?;
    let mut profiles = Vec::with_capacity(raw_profiles.len());
    for profile in &raw_profiles {
        let sod_conflicts = sod::profile_conflicts_for_profile(profile.id).await?;
        profiles.push(ProfileWithConflicts {
            id: profile.id,
            name: profile.name.clone(),
            label_pt: profile.label_pt.clone(),
            description: profile.description.clone(),
            sod_conflicts,
        });
    }

    let registrations = MemberOabRegistration::query()
        .filter(MemberOabRegistration::firm_id.eq(ctx.firm.id))
        .order_by(MemberOabRegistration::id.asc())
        .get()
        .await?;
    let mut members = Vec::with_capacity(memberships.len());

    for m in memberships {
        let member_user = User::find_or_fail(m.user_id).await?;
        let profile_label = raw_profiles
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
            status: m.status,
            removed: m.removed_at.is_some(),
            last_accessed_at: m.last_accessed_at.map(|ts| ts.to_string()),
            invited_at: m.invited_at.map(|ts| ts.to_string()),
            invite_expires_at: m.invite_expires_at.map(|ts| ts.to_string()),
            suspended_at: m.suspended_at.map(|ts| ts.to_string()),
            suspension_reason: m.suspension_reason,
            revision: m.revision,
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
        if input.profile_id != member.profile_id {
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
                user_lifecycle::ensure_not_last_active_admin(firm_id, &member).await?;
            }
        }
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

    let conflicts = sod::profile_conflicts_for_profile(input.profile_id).await?;
    let status_message = if conflicts.is_empty() {
        i18n::msg_profile_updated_pt_br().to_string()
    } else {
        let pairs: Vec<&str> = conflicts.iter().map(|c| c.title_pt).collect();
        format!(
            "{} Aviso de segregação de funções (SoD): este perfil acumula pares conflitantes ({}).",
            i18n::msg_profile_updated_pt_br(),
            pairs.join("; ")
        )
    };

    Ok(Redirect::to("/adm/users").with("status", status_message))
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
    if membership.removed_at.is_some() || membership.status == MEMBER_STATUS_REMOVED {
        return Ok(Redirect::to("/adm/users"));
    }
    if membership.user_id == user.id {
        return Err(member_error("Você não pode remover a si mesmo do escritório."));
    }
    user_lifecycle::ensure_not_last_active_admin(ctx.firm.id, &membership).await?;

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
    let origin = request.origin();
    let input: InviteMemberInput = request.validate().await?;

    user_lifecycle::invite_member(user_lifecycle::InviteParams {
        firm: &ctx.firm,
        actor_user_id: user.id,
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
    let origin = request.origin();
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

    user_lifecycle::cancel_invite(ctx.firm.id, user.id, member_id, input.revision).await?;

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

#[derive(Serialize)]
struct AccessReviewHistoryRow {
    id: i64,
    reviewed_by_name: String,
    reviewed_at: String,
    member_count: i32,
    dormant_count: i32,
    over_privileged_count: i32,
    notes: Option<String>,
}

pub async fn access_review(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;

    let report = user_lifecycle::build_access_review(ctx.firm.id).await?;
    let raw_reviews = AccessReview::query()
        .filter(AccessReview::firm_id.eq(ctx.firm.id))
        .order_by(AccessReview::id.desc())
        .limit(20)
        .get()
        .await?;

    let mut reviews = Vec::with_capacity(raw_reviews.len());
    for rev in raw_reviews {
        let reviewer_name = User::find(rev.reviewed_by_user_id)
            .await?
            .map(|u| u.name)
            .unwrap_or_else(|| format!("Usuário #{}", rev.reviewed_by_user_id));
        reviews.push(AccessReviewHistoryRow {
            id: rev.id,
            reviewed_by_name: reviewer_name,
            reviewed_at: rev.reviewed_at.to_string(),
            member_count: rev.member_count,
            dormant_count: rev.dormant_count,
            over_privileged_count: rev.over_privileged_count,
            notes: rev.notes,
        });
    }

    Ok(inertia::render(
        "Erp/Adm/AccessReview",
        props! {
            firm => ctx.firm,
            report => report,
            reviews => reviews,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .into_response()
    .with_header("cache-control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmAccessReviewInput {
    #[validate(max_length(1000))]
    pub notes: Option<String>,
}

pub async fn confirm_access_review(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<ConfirmAccessReviewInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;

    user_lifecycle::confirm_access_review(ctx.firm.id, user.id, input.notes.as_deref()).await?;

    Ok(Redirect::to("/adm/users/revisao-acessos").with("status", "Revisão de acessos confirmada e registrada."))
}

pub async fn export_access_review_csv(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmUserPolicy::manage, ctx.firm.id).await?;
    crate::services::export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;

    let csv = user_lifecycle::access_review_csv(ctx.firm.id).await?;
    let row_count = csv.lines().count().saturating_sub(1);
    crate::services::export_guard::record_export(ctx.firm.id, user.id, "access_review_csv", row_count).await?;
    Ok(Response::new(csv)
        .with_header("content-type", "text/csv; charset=utf-8")
        .with_header("content-disposition", "attachment; filename=\"revisao-acessos.csv\"")
        .with_header("cache-control", "private, no-store"))
}

async fn ensure_firm_member(firm_id: i64, member_id: i64) -> laravel::Result<FirmUser> {
    FirmUser::query()
        .filter(FirmUser::id.eq(member_id) & FirmUser::firm_id.eq(firm_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

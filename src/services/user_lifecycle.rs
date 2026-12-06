use laravel::db;
use laravel::mail;
use laravel::model::{create, update};
use laravel::prelude::ToSpan;
use laravel::str;
use laravel::time::Timestamp;
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::json;
use sha2::Digest;

use crate::mail::MemberInviteMail;
use crate::models::profile::{
    MANAGE_TEAM_PERMISSION, MEMBER_STATUS_ACTIVE, MEMBER_STATUS_INVITED, MEMBER_STATUS_REMOVED, MEMBER_STATUS_SUSPENDED,
};
use crate::models::{AccessReview, Firm, FirmUser, Profile, User, record_activity};
use crate::services::{crm_funnel, sod};

pub const INVITE_TTL_DAYS: i64 = 7;
pub const DORMANT_DAYS: i64 = 90;
const USERS_MANAGE_PERMISSION: &str = "adm.users.manage";

pub fn mask_email(email: &str) -> String {
    let Some((local, domain)) = email.split_once('@') else {
        return "***".to_string();
    };
    let first = local.chars().next().unwrap_or('*');
    format!("{first}***@{domain}")
}

pub async fn is_existing_account(user: &User) -> laravel::Result<bool> {
    if user.email_verified_at.is_some() {
        return Ok(true);
    }
    FirmUser::query()
        .filter(FirmUser::user_id.eq(user.id) & FirmUser::status.ne(MEMBER_STATUS_INVITED))
        .exists()
        .await
}

pub fn hash_invite_token(raw: &str) -> String {
    hex::encode(sha2::Sha256::digest(raw.as_bytes()))
}

pub fn member_error(message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add("member".to_string(), message.to_string());
    errors.into()
}

pub fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field.to_string(), message.to_string());
    errors.into()
}

/// Immediately revokes sessions, remember-me tokens, delegated OAuth tokens, and user-started
/// in-flight background agent runs. Firm-owned background jobs keep running.
pub async fn revoke_member_access(firm_id: i64, user_id: i64) -> laravel::Result<()> {
    let now = laravel::now();
    let now_ts = now.timestamp();

    db::query!(
        "UPDATE agent_runs
         SET status = 'cancelled', error_code = 'member_revoked',
             finished_at = COALESCE(finished_at, {now_ts}), updated_at = {now_ts}
         WHERE firm_id = {firm_id} AND user_id = {user_id}
           AND status IN ('queued', 'running', 'awaiting_plan_approval')"
    )
    .update()
    .await?;

    db::query!("DELETE FROM connector_connections WHERE firm_id = {firm_id} AND user_id = {user_id}")
        .delete()
        .await?;
    db::query!("DELETE FROM connector_oauth_states WHERE firm_id = {firm_id} AND user_id = {user_id}")
        .delete()
        .await?;
    db::query!(
        "UPDATE break_glass_requests SET status = 'revoked', updated_at = {now_ts}
         WHERE firm_id = {firm_id} AND requester_user_id = {user_id} AND status IN ('pending', 'approved')"
    )
    .update()
    .await?;

    let has_other_active_firm = FirmUser::active_for_user(user_id).await?.is_some();
    if !has_other_active_firm {
        db::query!("UPDATE users SET remember_token = NULL, updated_at = {now} WHERE id = {user_id}")
            .update()
            .await?;
        db::query!("DELETE FROM sessions WHERE user_id = {user_id}")
            .delete()
            .await?;
    }

    Ok(())
}

pub async fn ensure_not_last_active_admin(firm_id: i64, membership: &FirmUser) -> laravel::Result<()> {
    if membership.status != MEMBER_STATUS_ACTIVE || !membership.active {
        return Ok(());
    }
    let is_manager = FirmUser::user_has_permission(membership.user_id, firm_id, USERS_MANAGE_PERMISSION).await?
        || FirmUser::user_has_permission(membership.user_id, firm_id, MANAGE_TEAM_PERMISSION).await?;
    if !is_manager {
        return Ok(());
    }

    let mut other_managers = 0;
    for other in FirmUser::query()
        .filter(
            FirmUser::firm_id.eq(firm_id)
                & FirmUser::active.eq(true)
                & FirmUser::status.eq(MEMBER_STATUS_ACTIVE)
                & FirmUser::removed_at.is_null()
                & FirmUser::id.ne(membership.id),
        )
        .get()
        .await?
    {
        if FirmUser::user_has_permission(other.user_id, firm_id, USERS_MANAGE_PERMISSION).await?
            || FirmUser::user_has_permission(other.user_id, firm_id, MANAGE_TEAM_PERMISSION).await?
        {
            other_managers += 1;
        }
    }
    if other_managers == 0 {
        return Err(member_error(
            "Não é possível suspender ou remover o último administrador ativo do escritório.",
        ));
    }
    Ok(())
}

pub struct InviteParams<'a> {
    pub firm: &'a Firm,
    pub actor_user_id: i64,
    pub name: &'a str,
    pub email: &'a str,
    pub profile_id: i64,
    pub supervision_kind: Option<&'a str>,
    pub supervisor_membership_id: Option<i64>,
    pub base_origin: &'a str,
}

pub async fn invite_member(params: InviteParams<'_>) -> laravel::Result<(FirmUser, String)> {
    let firm_id = params.firm.id;
    let normalized_email = params.email.trim().to_ascii_lowercase();
    let trimmed_name = params.name.trim();
    if trimmed_name.is_empty() {
        return Err(field_error("name", "Informe o nome do membro."));
    }
    if normalized_email.is_empty() {
        return Err(field_error("email", "Informe o e-mail do membro."));
    }

    let profile = Profile::find_or_fail(params.profile_id).await?;
    let supervised = profile.name == "SupervisedLawyer";
    let supervision_kind = if supervised {
        let kind = params.supervision_kind.unwrap_or("estagiario");
        if !matches!(kind, "estagiario" | "advogado_supervisionado") {
            return Err(field_error(
                "supervision_kind",
                "Selecione um tipo de supervisão válido.",
            ));
        }
        Some(kind.to_string())
    } else {
        None
    };

    if let Some(supervisor_id) = params.supervisor_membership_id {
        let eligible = db::query!(
            "SELECT fu.id FROM firm_user fu
             JOIN profiles p ON p.id = fu.profile_id
             WHERE fu.firm_id = {firm_id} AND fu.id = {supervisor_id}
               AND fu.active = true AND fu.status = 'ativo' AND fu.removed_at IS NULL
               AND p.name IN ('Administrator', 'AutonomousLawyer')"
        )
        .scalar::<i64>()
        .await?
        .is_some();
        if !supervised || !eligible {
            return Err(field_error(
                "supervisor_membership_id",
                "Selecione um advogado supervisor ativo do escritório.",
            ));
        }
    }

    let raw_token = str::random(48);
    let token_hash = hash_invite_token(&raw_token);
    let now = laravel::now();
    let expires_at = now.checked_add(INVITE_TTL_DAYS.days())?;
    let expires_at_str = expires_at.to_string();

    let membership = db::transaction(async |tx| {
        crm_funnel::lock_funnel(tx, firm_id).await?;
        let target_user =
            if let Some(existing) = User::query().filter(User::email.eq(&normalized_email)).first().await? {
                let already_in_firm = FirmUser::query()
                    .filter(FirmUser::firm_id.eq(firm_id) & FirmUser::user_id.eq(existing.id))
                    .first()
                    .await?;
                if already_in_firm.is_some() {
                    return Err(field_error(
                        "email",
                        "Este e-mail já possui vínculo ou convite registrado neste escritório.",
                    ));
                }
                existing
            } else {
                let random_password = str::random(64);
                create!(User {
                    name: trimmed_name.to_string(),
                    email: normalized_email.clone(),
                    email_verified_at: None::<Timestamp>,
                    password: random_password,
                })
                .await?
            };

        let membership = create!(FirmUser {
            firm_id: firm_id,
            user_id: target_user.id,
            profile_id: params.profile_id,
            active: false,
            status: MEMBER_STATUS_INVITED.to_string(),
            invited_by_user_id: Some(params.actor_user_id),
            invited_at: Some(now),
            invite_expires_at: Some(expires_at),
            invite_token_hash: Some(token_hash.clone()),
            supervision_kind: supervision_kind.clone(),
            supervisor_membership_id: params.supervisor_membership_id,
            revision: 1,
        })
        .await?;

        Ok::<_, laravel::Error>(membership)
    })
    .await?;

    record_activity(
        Some(firm_id),
        Some(params.actor_user_id),
        "firm_user.invited",
        Some("User"),
        Some(membership.user_id),
        json!({
            "membership_id": membership.id,
            "profile_id": params.profile_id,
            "expires_at": expires_at_str,
        }),
    )
    .await?;

    let accept_url = format!("{}/convites/{raw_token}", params.base_origin.trim_end_matches('/'));
    mail::to(normalized_email)
        .send(MemberInviteMail {
            firm_name: params.firm.name.clone(),
            invitee_name: trimmed_name.to_string(),
            accept_url,
            ttl_days: INVITE_TTL_DAYS,
        })
        .await?;

    Ok((membership, raw_token))
}

pub async fn resend_invite(
    firm: &Firm,
    actor_user_id: i64,
    member_id: i64,
    expected_revision: i64,
    base_origin: &str,
) -> laravel::Result<String> {
    let firm_id = firm.id;
    let raw_token = str::random(48);
    let token_hash = hash_invite_token(&raw_token);
    let now = laravel::now();
    let expires_at = now.checked_add(INVITE_TTL_DAYS.days())?;
    let expires_at_str = expires_at.to_string();

    let target_user_id = db::query!(
        "UPDATE firm_user
         SET invite_token_hash = {token_hash}, invited_at = {now}, invite_expires_at = {expires_at},
             invited_by_user_id = {actor_user_id}, revision = revision + 1, updated_at = {now}
         WHERE id = {member_id} AND firm_id = {firm_id} AND status = {MEMBER_STATUS_INVITED}
           AND removed_at IS NULL AND revision = {expected_revision}
         RETURNING user_id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| member_error("O convite foi alterado em outra aba ou não está mais pendente. Atualize a página."))?;

    let target_user = User::find_or_fail(target_user_id).await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "firm_user.invite_resent",
        Some("User"),
        Some(target_user_id),
        json!({
            "membership_id": member_id,
            "expires_at": expires_at_str,
        }),
    )
    .await?;

    let accept_url = format!("{}/convites/{raw_token}", base_origin.trim_end_matches('/'));
    mail::to(target_user.email)
        .send(MemberInviteMail {
            firm_name: firm.name.clone(),
            invitee_name: target_user.name,
            accept_url,
            ttl_days: INVITE_TTL_DAYS,
        })
        .await?;

    Ok(raw_token)
}

pub async fn cancel_invite(
    firm_id: i64,
    actor_user_id: i64,
    member_id: i64,
    expected_revision: i64,
) -> laravel::Result<()> {
    let deleted_user_id = db::query!(
        "DELETE FROM firm_user
         WHERE id = {member_id} AND firm_id = {firm_id} AND status = {MEMBER_STATUS_INVITED}
           AND removed_at IS NULL AND revision = {expected_revision}
         RETURNING user_id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| member_error("O convite foi alterado em outra aba ou não está mais pendente. Atualize a página."))?;

    let has_other_memberships = FirmUser::query()
        .filter(FirmUser::user_id.eq(deleted_user_id))
        .exists()
        .await?;
    if !has_other_memberships {
        let user = User::find(deleted_user_id).await?;
        if user.is_some_and(|u| u.email_verified_at.is_none() && u.deleted_at.is_none()) {
            db::query!("DELETE FROM users WHERE id = {deleted_user_id}")
                .delete()
                .await?;
        }
    }

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "firm_user.invite_cancelled",
        Some("User"),
        Some(deleted_user_id),
        json!({
            "membership_id": member_id,
        }),
    )
    .await?;

    Ok(())
}

pub async fn find_pending_invite_by_token(raw_token: &str) -> laravel::Result<Option<FirmUser>> {
    let token_hash = hash_invite_token(raw_token);
    let Some(membership) = FirmUser::query()
        .filter(
            FirmUser::invite_token_hash.eq(token_hash)
                & FirmUser::status.eq(MEMBER_STATUS_INVITED)
                & FirmUser::removed_at.is_null(),
        )
        .first()
        .await?
    else {
        return Ok(None);
    };
    let now_ts: Timestamp = laravel::now().into();
    if membership.invite_expires_at.is_none_or(|exp| exp <= now_ts) {
        return Ok(None);
    }
    Ok(Some(membership))
}

pub async fn accept_new_user_invite(
    raw_token: &str,
    name: Option<&str>,
    password: &laravel::hash::Password,
) -> laravel::Result<User> {
    let token_hash = hash_invite_token(raw_token);
    let now = laravel::now();

    let Some(membership) = find_pending_invite_by_token(raw_token).await? else {
        return Err(field_error("token", "Este convite é inválido ou já expirou."));
    };

    let mut user = User::find_or_fail(membership.user_id).await?;
    if is_existing_account(&user).await? {
        return Err(field_error(
            "token",
            "Esta conta já existe. Autentique-se com sua senha atual para aceitar o convite.",
        ));
    }

    let claimed = db::query!(
        "UPDATE firm_user
         SET status = {MEMBER_STATUS_ACTIVE}, active = true, accepted_at = {now},
             invite_token_hash = NULL, invite_expires_at = NULL,
             last_accessed_at = {now}, revision = revision + 1, updated_at = {now}
         WHERE id = {membership.id} AND status = {MEMBER_STATUS_INVITED}
           AND invite_token_hash = {token_hash} AND invite_expires_at > {now}
         RETURNING id"
    )
    .scalar::<i64>()
    .await?;

    if claimed.is_none() {
        return Err(field_error("token", "Este convite já foi utilizado ou expirou."));
    }

    let next_name = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| user.name.clone());
    let verified_at = user.email_verified_at.unwrap_or(now.into());

    update!(user {
        name: next_name,
        password: password,
        email_verified_at: Some(verified_at),
    })
    .await?;

    record_activity(
        Some(membership.firm_id),
        Some(user.id),
        "firm_user.invite_accepted",
        Some("User"),
        Some(user.id),
        json!({
            "membership_id": membership.id,
        }),
    )
    .await?;

    Ok(user)
}

pub async fn accept_existing_user_invite(raw_token: &str, authenticated_user_id: i64) -> laravel::Result<User> {
    let token_hash = hash_invite_token(raw_token);
    let now = laravel::now();

    let Some(membership) = find_pending_invite_by_token(raw_token).await? else {
        return Err(field_error("token", "Este convite é inválido ou já expirou."));
    };
    if membership.user_id != authenticated_user_id {
        return Err(field_error(
            "token",
            "Este convite pertence a outro usuário. Autentique-se com a conta convidada.",
        ));
    }

    let claimed = db::query!(
        "UPDATE firm_user
         SET status = {MEMBER_STATUS_ACTIVE}, active = true, accepted_at = {now},
             invite_token_hash = NULL, invite_expires_at = NULL,
             last_accessed_at = {now}, revision = revision + 1, updated_at = {now}
         WHERE id = {membership.id} AND user_id = {authenticated_user_id}
           AND status = {MEMBER_STATUS_INVITED}
           AND invite_token_hash = {token_hash} AND invite_expires_at > {now}
         RETURNING id"
    )
    .scalar::<i64>()
    .await?;

    if claimed.is_none() {
        return Err(field_error("token", "Este convite já foi utilizado ou expirou."));
    }

    let user = User::find_or_fail(authenticated_user_id).await?;

    record_activity(
        Some(membership.firm_id),
        Some(user.id),
        "firm_user.invite_accepted",
        Some("User"),
        Some(user.id),
        json!({
            "membership_id": membership.id,
        }),
    )
    .await?;

    Ok(user)
}

pub async fn suspend_member(
    firm_id: i64,
    actor_user_id: i64,
    member_id: i64,
    expected_revision: i64,
    reason: &str,
) -> laravel::Result<()> {
    let trimmed_reason = reason.trim();
    if trimmed_reason.is_empty() {
        return Err(field_error("reason", "Informe o motivo da suspensão."));
    }

    let now = laravel::now();
    let target_user_id = db::transaction(async |tx| {
        crm_funnel::lock_funnel(tx, firm_id).await?;
        let Some(membership) = tx
            .query("SELECT * FROM firm_user WHERE id = $1 AND firm_id = $2 FOR UPDATE")
            .bind(member_id)
            .bind(firm_id)
            .select_one_as::<FirmUser>()
            .await?
        else {
            return Err(laravel::abort(404));
        };

        if membership.removed_at.is_some() || membership.status == MEMBER_STATUS_REMOVED {
            return Err(member_error("Este membro já foi removido do escritório."));
        }
        if membership.user_id == actor_user_id {
            return Err(member_error("Você não pode suspender a si mesmo do escritório."));
        }
        if membership.status != MEMBER_STATUS_ACTIVE {
            return Err(member_error("Apenas membros ativos podem ser suspensos."));
        }

        ensure_not_last_active_admin(firm_id, &membership).await?;

        let updated_id = db::query!(
            "UPDATE firm_user
             SET active = false, status = {MEMBER_STATUS_SUSPENDED},
                 suspended_at = {now}, suspended_by_user_id = {actor_user_id},
                 suspension_reason = {trimmed_reason}, revision = revision + 1, updated_at = {now}
             WHERE id = {member_id} AND firm_id = {firm_id}
               AND status = {MEMBER_STATUS_ACTIVE} AND removed_at IS NULL
               AND revision = {expected_revision}
             RETURNING id"
        )
        .scalar::<i64>()
        .await?;

        if updated_id.is_none() {
            return Err(member_error(
                "Os dados deste membro foram alterados em outra aba. Atualize a página e tente novamente.",
            ));
        }

        Ok::<_, laravel::Error>(membership.user_id)
    })
    .await?;

    revoke_member_access(firm_id, target_user_id).await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "firm_user.suspended",
        Some("User"),
        Some(target_user_id),
        json!({
            "membership_id": member_id,
            "reason": trimmed_reason,
        }),
    )
    .await?;

    Ok(())
}

pub async fn reactivate_member(
    firm_id: i64,
    actor_user_id: i64,
    member_id: i64,
    expected_revision: i64,
) -> laravel::Result<()> {
    let Some(membership) = FirmUser::query()
        .filter(FirmUser::id.eq(member_id) & FirmUser::firm_id.eq(firm_id))
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };

    if membership.removed_at.is_some() || membership.status == MEMBER_STATUS_REMOVED {
        return Err(member_error("Membros removidos não podem ser reativados."));
    }
    if membership.status != MEMBER_STATUS_SUSPENDED {
        return Err(member_error("Apenas membros suspensos podem ser reativados."));
    }

    let now = laravel::now();
    let updated_id = db::query!(
        "UPDATE firm_user
         SET active = true, status = {MEMBER_STATUS_ACTIVE},
             suspended_at = NULL, suspended_by_user_id = NULL, suspension_reason = NULL,
             revision = revision + 1, updated_at = {now}
         WHERE id = {member_id} AND firm_id = {firm_id}
           AND status = {MEMBER_STATUS_SUSPENDED} AND removed_at IS NULL
           AND revision = {expected_revision}
         RETURNING id"
    )
    .scalar::<i64>()
    .await?;

    if updated_id.is_none() {
        return Err(member_error(
            "Os dados deste membro foram alterados em outra aba. Atualize a página e tente novamente.",
        ));
    }

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "firm_user.reactivated",
        Some("User"),
        Some(membership.user_id),
        json!({
            "membership_id": membership.id,
        }),
    )
    .await?;

    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct AccessReviewMemberRow {
    pub membership_id: i64,
    pub user_id: i64,
    pub name: String,
    pub email: String,
    pub status: String,
    pub profile_name: String,
    pub profile_label: String,
    pub permissions: Vec<String>,
    pub last_accessed_at: Option<String>,
    pub is_dormant: bool,
    pub is_over_privileged: bool,
    pub over_privileged_reasons: Vec<String>,
    pub sod_conflicts: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AccessReviewReport {
    pub members: Vec<AccessReviewMemberRow>,
    pub dormant_count: i32,
    pub over_privileged_count: i32,
    pub dormant_days_threshold: i64,
}

pub async fn build_access_review(firm_id: i64) -> laravel::Result<AccessReviewReport> {
    let now = laravel::now();
    let dormant_cutoff: Timestamp = now.checked_sub(DORMANT_DAYS.days())?.into();

    let memberships = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_id))
        .order_by(FirmUser::id.asc())
        .get()
        .await?;

    let profiles = Profile::query().order_by(Profile::id.asc()).get().await?;
    let mut rows = Vec::with_capacity(memberships.len());
    let mut dormant_count = 0i32;
    let mut over_privileged_count = 0i32;

    for membership in memberships {
        let user = User::find_or_fail(membership.user_id).await?;
        let profile = profiles.iter().find(|p| p.id == membership.profile_id);
        let profile_name = profile.map(|p| p.name.clone()).unwrap_or_default();
        let profile_label = profile.map(|p| p.label_pt.clone()).unwrap_or_else(|| "—".to_string());
        let permissions = membership.permission_keys().await?;
        let conflicts = sod::profile_permission_conflicts(&permissions);
        let sod_conflicts: Vec<String> = conflicts.iter().map(|c| c.title_pt.to_string()).collect();

        let activity_anchor = membership
            .last_accessed_at
            .or(membership.accepted_at)
            .unwrap_or(membership.created_at);
        let is_dormant = membership.status == MEMBER_STATUS_ACTIVE && activity_anchor < dormant_cutoff;
        if is_dormant {
            dormant_count += 1;
        }

        let mut over_privileged_reasons = Vec::new();
        if membership.status == MEMBER_STATUS_ACTIVE {
            if profile_name == "Administrator" {
                over_privileged_reasons.push("Perfil Administrador com acesso irrestrito".to_string());
            }
            if !sod_conflicts.is_empty() {
                over_privileged_reasons.push(format!("Acumula funções conflitantes (SoD): {}", sod_conflicts.len()));
            }
        }
        let is_over_privileged = !over_privileged_reasons.is_empty();
        if is_over_privileged {
            over_privileged_count += 1;
        }

        rows.push(AccessReviewMemberRow {
            membership_id: membership.id,
            user_id: user.id,
            name: user.name,
            email: user.email,
            status: membership.status,
            profile_name,
            profile_label,
            permissions,
            last_accessed_at: membership.last_accessed_at.map(|ts| ts.to_string()),
            is_dormant,
            is_over_privileged,
            over_privileged_reasons,
            sod_conflicts,
        });
    }

    Ok(AccessReviewReport {
        members: rows,
        dormant_count,
        over_privileged_count,
        dormant_days_threshold: DORMANT_DAYS,
    })
}

pub async fn confirm_access_review(
    firm_id: i64,
    actor_user_id: i64,
    notes: Option<&str>,
) -> laravel::Result<AccessReview> {
    let report = build_access_review(firm_id).await?;
    let now = laravel::now();
    let trimmed_notes = notes.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);

    let review = create!(AccessReview {
        firm_id,
        reviewed_by_user_id: actor_user_id,
        reviewed_at: now,
        member_count: report.members.len() as i32,
        dormant_count: report.dormant_count,
        over_privileged_count: report.over_privileged_count,
        notes: trimmed_notes,
    })
    .await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "access_review.confirmed",
        Some("AccessReview"),
        Some(review.id),
        json!({
            "member_count": review.member_count,
            "dormant_count": review.dormant_count,
            "over_privileged_count": review.over_privileged_count,
        }),
    )
    .await?;

    Ok(review)
}

pub async fn access_review_csv(firm_id: i64) -> laravel::Result<String> {
    let report = build_access_review(firm_id).await?;
    let mut out = String::from(
        "membro_id,usuario_id,nome,email,status,perfil,ultimo_acesso,dormente,privilegio_elevado,conflitos_sod,permissoes\n",
    );
    for row in report.members {
        let last_access = row.last_accessed_at.as_deref().unwrap_or("nunca");
        let conflicts = row.sod_conflicts.join("; ");
        let perms = row.permissions.join("; ");
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{}\n",
            row.membership_id,
            row.user_id,
            csv_cell(&row.name),
            csv_cell(&row.email),
            csv_cell(&row.status),
            csv_cell(&row.profile_label),
            csv_cell(last_access),
            if row.is_dormant { "sim" } else { "nao" },
            if row.is_over_privileged { "sim" } else { "nao" },
            csv_cell(&conflicts),
            csv_cell(&perms),
        ));
    }
    Ok(out)
}

fn csv_cell(value: &str) -> String {
    let safe = if value.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{value}")
    } else {
        value.to_string()
    };
    let escaped = safe.replace('"', "\"\"");
    format!("\"{escaped}\"")
}

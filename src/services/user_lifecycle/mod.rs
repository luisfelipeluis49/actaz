use laravel::db;
use laravel::str;
use laravel::validation::InvalidInput;
use sha2::Digest;

use crate::models::agent_runtime::RUN_STATUS_AWAITING_APPROVAL;
use crate::models::profile::{MANAGE_TEAM_PERMISSION, MEMBER_STATUS_ACTIVE, MEMBER_STATUS_INVITED};
use crate::models::{FirmUser, User};

mod access_review;
mod invites;
mod membership;
mod pending_invites;

pub use access_review::{
    AccessReviewMemberRow, AccessReviewReport, access_review_csv, build_access_review, confirm_access_review,
};
pub use invites::{
    InviteParams, IssuedInvite, accept_existing_user_invite, accept_new_user_invite, find_pending_invite_by_token,
    invite_member, issue_invite,
};
pub use membership::{reactivate_member, suspend_member};
pub use pending_invites::{cancel_invite, renew_invite, resend_invite};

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
    field_error("member", message)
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
           AND status IN ('queued', 'running', {RUN_STATUS_AWAITING_APPROVAL})"
    )
    .update()
    .await?;

    db::query!("DELETE FROM connector_connections WHERE firm_id = {firm_id} AND user_id = {user_id}")
        .delete()
        .await?;
    db::query!("DELETE FROM connector_oauth_states WHERE firm_id = {firm_id} AND user_id = {user_id}")
        .delete()
        .await?;
    crate::services::public_api::revoke_all_for_member(firm_id, user_id).await?;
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

//! Changes to an invitation that nobody has accepted yet: a new link, or its end.

use laravel::db;
use serde_json::json;

use super::invites::{InviteToken, IssuedInvite, accept_url, ensure_invite_can_leave, record_invite_activity};
use super::member_error;
use crate::models::profile::MEMBER_STATUS_INVITED;
use crate::models::{Firm, FirmUser, User};

/// Sends a pending invitation again, with a new link. The old link stops working.
pub async fn resend_invite(
    firm: &Firm,
    actor_user_id: i64,
    member_id: i64,
    expected_revision: i64,
    base_origin: &str,
) -> laravel::Result<String> {
    ensure_invite_can_leave("member")?;
    let pending = (member_id, expected_revision);
    let invite = renew_invite(firm, Some(actor_user_id), pending, base_origin).await?;
    invite.send().await?;
    Ok(invite.raw_token)
}

/// Gives a pending invitation a new link without sending it. The old link stops working.
pub async fn renew_invite(
    firm: &Firm,
    actor_user_id: Option<i64>,
    (member_id, expected_revision): (i64, i64),
    base_origin: &str,
) -> laravel::Result<IssuedInvite> {
    let token = InviteToken::issue()?;
    replace_invite_token((firm.id, member_id), (actor_user_id, expected_revision), &token).await?;
    let membership = FirmUser::find_or_fail(member_id).await?;
    let invitee = User::find_or_fail(membership.user_id).await?;
    let metadata = json!({ "membership_id": member_id, "expires_at": token.expires_at.to_string() });
    let subject = (firm.id, invitee.id);
    record_invite_activity(subject, actor_user_id, "firm_user.invite_resent", metadata).await?;
    Ok(IssuedInvite {
        membership,
        accept_url: accept_url(base_origin, &token.raw),
        raw_token: token.raw,
        email: invitee.email,
        name: invitee.name,
        firm_name: firm.name.clone(),
    })
}

async fn replace_invite_token(
    (firm_id, member_id): (i64, i64),
    (actor_user_id, expected_revision): (Option<i64>, i64),
    token: &InviteToken,
) -> laravel::Result<()> {
    let (token_hash, now, expires_at) = (&token.hash, &token.now, &token.expires_at);
    db::query!(
        "UPDATE firm_user
         SET invite_token_hash = {token_hash}, invited_at = {now}, invite_expires_at = {expires_at},
             invited_by_user_id = {actor_user_id}, revision = revision + 1, updated_at = {now}
         WHERE id = {member_id} AND firm_id = {firm_id} AND status = {MEMBER_STATUS_INVITED}
           AND removed_at IS NULL AND revision = {expected_revision}
         RETURNING user_id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| member_error(STALE_INVITE))?;
    Ok(())
}

const STALE_INVITE: &str = "O convite foi alterado em outra aba ou não está mais pendente. Atualize a página.";

pub async fn cancel_invite(
    firm_id: i64,
    actor_user_id: Option<i64>,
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
    .ok_or_else(|| member_error(STALE_INVITE))?;
    delete_unused_invitee(deleted_user_id).await?;

    let metadata = json!({ "membership_id": member_id });
    let subject = (firm_id, deleted_user_id);
    record_invite_activity(subject, actor_user_id, "firm_user.invite_cancelled", metadata).await
}

/// Deletes the account created for an invite when it has no other membership and never signed in.
async fn delete_unused_invitee(user_id: i64) -> laravel::Result<()> {
    let has_other_memberships = FirmUser::query().filter(FirmUser::user_id.eq(user_id)).exists().await?;
    if has_other_memberships {
        return Ok(());
    }
    let user = User::find(user_id).await?;
    if user.is_some_and(|u| u.email_verified_at.is_none() && u.deleted_at.is_none()) {
        db::query!("DELETE FROM users WHERE id = {user_id}").delete().await?;
    }
    Ok(())
}

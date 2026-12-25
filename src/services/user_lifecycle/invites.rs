use laravel::db;
use laravel::mail;
use laravel::model::{create, update};
use laravel::prelude::ToSpan;
use laravel::str;
use laravel::time::Timestamp;
use serde_json::json;

use super::{INVITE_TTL_DAYS, field_error, hash_invite_token, is_existing_account};
use crate::mail::MemberInviteMail;
use crate::models::profile::{MEMBER_STATUS_ACTIVE, MEMBER_STATUS_INVITED};
use crate::models::{Firm, FirmUser, Profile, User, record_activity};
use crate::services::crm_funnel;
use crate::services::mail_delivery::mail_goes_to_the_log;

pub struct InviteParams<'a> {
    pub firm: &'a Firm,
    /// The member who invites, or `None` for the operator's console (`firm:create`).
    pub actor_user_id: Option<i64>,
    pub name: &'a str,
    pub email: &'a str,
    pub profile_id: i64,
    pub supervision_kind: Option<&'a str>,
    pub supervisor_membership_id: Option<i64>,
    pub base_origin: &'a str,
}

/// A fresh invite token: the raw value goes to the invitee, only its hash is stored.
pub(super) struct InviteToken {
    pub(super) raw: String,
    pub(super) hash: String,
    pub(super) now: laravel::time::ZonedDateTime,
    pub(super) expires_at: laravel::time::ZonedDateTime,
}

impl InviteToken {
    pub(super) fn issue() -> laravel::Result<Self> {
        let raw = str::random(48);
        let hash = hash_invite_token(&raw);
        let now = laravel::now();
        let expires_at = now.checked_add(INVITE_TTL_DAYS.days())?;
        Ok(Self {
            raw,
            hash,
            now,
            expires_at,
        })
    }
}

/// A stored invitation whose e-mail has not left yet.
pub struct IssuedInvite {
    pub membership: FirmUser,
    /// Secret: whoever opens it first gets the membership.
    pub accept_url: String,
    pub(super) raw_token: String,
    pub(super) email: String,
    pub(super) name: String,
    pub(super) firm_name: String,
}

impl IssuedInvite {
    pub async fn send(&self) -> laravel::Result<()> {
        send_invite_mail(&self.email, &self.firm_name, &self.name, &self.accept_url).await
    }
}

pub async fn invite_member(params: InviteParams<'_>) -> laravel::Result<(FirmUser, String)> {
    ensure_invite_can_leave("email")?;
    let invite = issue_invite(params).await?;
    invite.send().await?;
    Ok((invite.membership, invite.raw_token))
}

/// Refuses an invitation whose secret link would end in the log of a production server.
pub(super) fn ensure_invite_can_leave(field: &str) -> laravel::Result<()> {
    if mail_goes_to_the_log(&laravel::config()) {
        return Err(field_error(
            field,
            "Este servidor não está configurado para enviar e-mails. Avise o responsável pelo sistema.",
        ));
    }
    Ok(())
}

/// Stores the invitation without sending it.
pub async fn issue_invite(params: InviteParams<'_>) -> laravel::Result<IssuedInvite> {
    let firm_id = params.firm.id;
    let (normalized_email, trimmed_name) = validated_identity(&params)?;
    let supervision_kind = validated_supervision(&params).await?;
    let token = InviteToken::issue()?;

    let membership = db::transaction(async |tx| {
        crm_funnel::lock_funnel(tx, firm_id).await?;
        let target_user = invitee_user(firm_id, trimmed_name, &normalized_email).await?;
        create_invited_membership(&params, target_user.id, supervision_kind, &token).await
    })
    .await?;

    record_invited(&params, &membership, &token).await?;
    Ok(IssuedInvite {
        membership,
        accept_url: accept_url(params.base_origin, &token.raw),
        raw_token: token.raw,
        email: normalized_email,
        name: trimmed_name.to_owned(),
        firm_name: params.firm.name.clone(),
    })
}

async fn record_invited(params: &InviteParams<'_>, membership: &FirmUser, token: &InviteToken) -> laravel::Result<()> {
    let metadata = json!({
        "membership_id": membership.id,
        "profile_id": params.profile_id,
        "expires_at": token.expires_at.to_string(),
    });
    let subject = (params.firm.id, membership.user_id);
    record_invite_activity(subject, params.actor_user_id, "firm_user.invited", metadata).await
}

/// Without an actor, the operator did it on the console.
pub(super) async fn record_invite_activity(
    (firm_id, user_id): (i64, i64),
    actor_user_id: Option<i64>,
    action: &str,
    mut metadata: serde_json::Value,
) -> laravel::Result<()> {
    if actor_user_id.is_none() {
        metadata["source"] = json!("console");
    }
    record_activity(
        Some(firm_id),
        actor_user_id,
        action,
        Some("User"),
        Some(user_id),
        metadata,
    )
    .await?;
    Ok(())
}

pub(super) fn accept_url(base_origin: &str, raw_token: &str) -> String {
    format!("{}/convites/{raw_token}", base_origin.trim_end_matches('/'))
}

fn validated_identity<'a>(params: &InviteParams<'a>) -> laravel::Result<(String, &'a str)> {
    let normalized_email = params.email.trim().to_ascii_lowercase();
    let trimmed_name = params.name.trim();
    if trimmed_name.is_empty() {
        return Err(field_error("name", "Informe o nome do membro."));
    }
    if normalized_email.is_empty() {
        return Err(field_error("email", "Informe o e-mail do membro."));
    }
    Ok((normalized_email, trimmed_name))
}

async fn create_invited_membership(
    params: &InviteParams<'_>,
    user_id: i64,
    supervision_kind: Option<String>,
    token: &InviteToken,
) -> laravel::Result<FirmUser> {
    create!(FirmUser {
        firm_id: params.firm.id,
        user_id: user_id,
        profile_id: params.profile_id,
        active: false,
        status: MEMBER_STATUS_INVITED.to_string(),
        invited_by_user_id: params.actor_user_id,
        invited_at: Some(token.now.clone()),
        invite_expires_at: Some(token.expires_at.clone()),
        invite_token_hash: Some(token.hash.clone()),
        supervision_kind: supervision_kind,
        supervisor_membership_id: params.supervisor_membership_id,
        revision: 1,
    })
    .await
}

/// The supervision kind of a supervised profile (`None` for any other), after checking the kind and the supervisor.
async fn validated_supervision(params: &InviteParams<'_>) -> laravel::Result<Option<String>> {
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
        let firm_id = params.firm.id;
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
    Ok(supervision_kind)
}

/// The existing account for `email` (rejected when it already has a membership in the firm), or a new one.
async fn invitee_user(firm_id: i64, name: &str, email: &str) -> laravel::Result<User> {
    let Some(existing) = User::query().filter(User::email.eq(email)).first().await? else {
        let random_password = str::random(64);
        return create!(User {
            name: name.to_string(),
            email: email.to_owned(),
            email_verified_at: None::<Timestamp>,
            password: random_password,
        })
        .await;
    };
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
    Ok(existing)
}

async fn send_invite_mail(email: &str, firm_name: &str, invitee_name: &str, accept_url: &str) -> laravel::Result<()> {
    mail::to(email.to_owned())
        .send(MemberInviteMail {
            firm_name: firm_name.to_owned(),
            invitee_name: invitee_name.to_owned(),
            accept_url: accept_url.to_owned(),
            ttl_days: INVITE_TTL_DAYS,
        })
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

    claim_new_user_invite(&membership, &token_hash, &now).await?;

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
    record_invite_accepted(&membership, user.id).await?;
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

    claim_existing_user_invite(&membership, authenticated_user_id, &token_hash, &now).await?;

    let user = User::find_or_fail(authenticated_user_id).await?;
    record_invite_accepted(&membership, user.id).await?;
    Ok(user)
}

async fn claim_new_user_invite(
    membership: &FirmUser,
    token_hash: &str,
    now: &laravel::time::ZonedDateTime,
) -> laravel::Result<()> {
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
    Ok(())
}

async fn claim_existing_user_invite(
    membership: &FirmUser,
    authenticated_user_id: i64,
    token_hash: &str,
    now: &laravel::time::ZonedDateTime,
) -> laravel::Result<()> {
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
    Ok(())
}

async fn record_invite_accepted(membership: &FirmUser, user_id: i64) -> laravel::Result<()> {
    record_activity(
        Some(membership.firm_id),
        Some(user_id),
        "firm_user.invite_accepted",
        Some("User"),
        Some(user_id),
        json!({
            "membership_id": membership.id,
        }),
    )
    .await?;
    Ok(())
}

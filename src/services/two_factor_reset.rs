//! Switching off the second factor of somebody who lost the phone and the recovery codes (#519, ADR 0062).
//!
//! Two doors: an administrator of the firm, for another member, and whoever runs the server (`user:reset-2fa`), for a
//! firm whose only administrator is locked out. The second factor belongs to the person and not to one firm, so a firm
//! may not take it away from somebody who also works for another one.

use laravel::db;
use serde_json::{Value, json};

use crate::mail::TwoFactorResetMail;
use crate::models::profile::{MEMBER_STATUS_ACTIVE, MEMBER_STATUS_INVITED, MEMBER_STATUS_REMOVED};
use crate::models::{Firm, FirmUser, User, record_activity};
use crate::services::mail_outbox::{self, CATEGORY_TWO_FACTOR_RESET, DeliverMailOutbox, NewOutboxMail};
use crate::services::security_hardening::{end_all_sessions, user_has_enabled_2fa};
use crate::services::user_lifecycle::member_error;
use crate::support::validation::field_error;

/// Longest reason that is stored.
pub const MAX_REASON: usize = 500;

/// Says nothing about another firm, because its existence is not the business of this one.
const NOT_BY_A_FIRM: &str = "A verificação em duas etapas desta conta não pode ser redefinida pelo escritório. A pessoa \
                             deve usar um código de recuperação ou pedir ajuda ao suporte do sistema.";

/// The member whose second factor may be reset by `actor_id`. Asked before the administrator's password, so a refused
/// request uses up neither an attempt nor a code.
pub async fn find_target(firm_id: i64, actor_id: i64, member_id: i64) -> laravel::Result<User> {
    let member = FirmUser::query()
        .filter(FirmUser::id.eq(member_id) & FirmUser::firm_id.eq(firm_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if member.user_id == actor_id {
        return Err(member_error(
            "Você não pode redefinir a sua própria verificação em duas etapas aqui. Peça a outro administrador.",
        ));
    }
    if member.status != MEMBER_STATUS_ACTIVE || member.removed_at.is_some() {
        return Err(member_error(
            "Só é possível redefinir a verificação de um membro ativo.",
        ));
    }
    if works_elsewhere(member.user_id, firm_id).await? {
        return Err(member_error(NOT_BY_A_FIRM));
    }
    if !user_has_enabled_2fa(member.user_id).await? {
        return Err(member_error("Este membro não usa a verificação em duas etapas."));
    }
    User::find_or_fail(member.user_id).await
}

/// A suspended membership counts too: the other firm may lift the suspension. An invitation does not count.
async fn works_elsewhere(user_id: i64, firm_id: i64) -> laravel::Result<bool> {
    FirmUser::query()
        .filter(
            FirmUser::user_id.eq(user_id)
                & FirmUser::firm_id.ne(firm_id)
                & FirmUser::removed_at.is_null()
                & FirmUser::status.ne(MEMBER_STATUS_REMOVED)
                & FirmUser::status.ne(MEMBER_STATUS_INVITED),
        )
        .exists()
        .await
}

/// Resets the second factor of a member. The caller checked the right to manage members, the password and the code of
/// the administrator.
pub async fn reset_by_administrator(firm: &Firm, actor: &User, member_id: i64, reason: &str) -> laravel::Result<()> {
    let reason = checked_reason(reason)?;
    db::transaction(async |tx| {
        // Again: checking the password took a moment, and the person may have been removed in the meantime.
        let target = find_target(firm.id, actor.id, member_id).await?;
        let mail = TwoFactorResetMail {
            name: &target.name,
            by: &format!("por {}, do escritório {}", actor.name, firm.name),
        };
        let metadata = json!({ "membership_id": member_id, "reason": reason, "source": "administrator" });
        switch_off(&target, Some(actor.id), metadata).await?;
        mail_outbox::enqueue_in_tx(tx, notice(firm.id, &target, &mail)?).await
    })
    .await?;
    deliver().await;
    Ok(())
}

/// Resets the second factor for whoever runs the server. They answer for all firms, so the person may be in several.
pub async fn reset_by_operator(email: &str, reason: &str) -> laravel::Result<()> {
    let reason = checked_reason(reason)?;
    let email = email.trim().to_lowercase();
    let user = User::query()
        .filter(User::email.eq(email.as_str()) & User::deleted_at.is_null())
        .first()
        .await?;
    let member = match &user {
        Some(user) => FirmUser::active_for_user(user.id).await?,
        None => None,
    };
    let Some((user, member)) = user.zip(member) else {
        return Err(laravel::Error::msg("Nenhum membro ativo tem este e-mail."));
    };
    if !user_has_enabled_2fa(user.id).await? {
        return Err(laravel::Error::msg("Esta conta não usa a verificação em duas etapas."));
    }
    db::transaction(async |tx| {
        let mail = TwoFactorResetMail {
            name: &user.name,
            by: "pelo responsável pelo servidor do ActaZ",
        };
        let metadata = json!({ "reason": reason, "source": "console" });
        switch_off(&user, None, metadata).await?;
        mail_outbox::enqueue_in_tx(tx, notice(member.firm_id, &user, &mail)?).await
    })
    .await?;
    deliver().await;
    Ok(())
}

fn checked_reason(reason: &str) -> laravel::Result<&str> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(field_error("reason", "Informe o motivo."));
    }
    if reason.chars().count() > MAX_REASON {
        return Err(field_error("reason", "Use no máximo 500 caracteres."));
    }
    Ok(reason)
}

/// The key and the recovery codes go, and with them every session: whoever holds the lost phone is out.
///
/// Every firm where the person is active finds it in its own log, because the login of its member became weaker.
async fn switch_off(target: &User, actor_id: Option<i64>, metadata: Value) -> laravel::Result<()> {
    db::query!("DELETE FROM user_two_factor WHERE user_id = {target.id}")
        .delete()
        .await?;
    end_all_sessions(target.id).await?;
    let memberships = FirmUser::query()
        .filter(
            FirmUser::user_id.eq(target.id)
                & FirmUser::active.eq(true)
                & FirmUser::status.eq(MEMBER_STATUS_ACTIVE)
                & FirmUser::removed_at.is_null(),
        )
        .order_by(FirmUser::id.asc())
        .get()
        .await?;
    for membership in memberships {
        let (firm_id, action) = (Some(membership.firm_id), "auth.2fa_reset");
        record_activity(
            firm_id,
            actor_id,
            action,
            Some("User"),
            Some(target.id),
            metadata.clone(),
        )
        .await?;
    }
    Ok(())
}

fn notice(firm_id: i64, target: &User, mail: &TwoFactorResetMail<'_>) -> laravel::Result<NewOutboxMail> {
    Ok(NewOutboxMail {
        firm_id,
        recipient_user_id: Some(target.id),
        recipient_email: target.email.clone(),
        subject: mail.subject(),
        text_body: mail.text_body()?,
        category: CATEGORY_TWO_FACTOR_RESET.to_owned(),
        dedupe_key: None,
    })
}

async fn deliver() {
    let _ = laravel::queue::dispatch(DeliverMailOutbox::default()).await;
}

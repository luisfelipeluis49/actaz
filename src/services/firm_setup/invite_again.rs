use laravel::db;
use laravel::validation::Validate;

use super::create::{InviteDelivery, administrator_profile, ensure_delivery};
use crate::config::public_address::firm_origin;
use crate::models::profile::MEMBER_STATUS_INVITED;
use crate::models::{Firm, FirmUser, User};
use crate::services::user_lifecycle::{InviteParams, IssuedInvite, cancel_invite, issue_invite, renew_invite};
use crate::support::validation::field_error;

/// The right administrator, when the first invitation went to a wrong address. The name is asked again: the wrong address
/// can belong to somebody of another firm, whose account and name are not ours to copy.
#[derive(Validate)]
pub struct RightPerson {
    #[validate(required, max_length(255))]
    admin_name: String,
    #[validate(required, email, max_length(255))]
    admin_email: String,
}

impl RightPerson {
    pub async fn check(name: &str, email: &str) -> laravel::Result<Self> {
        let person = Self {
            admin_name: name.trim().to_owned(),
            admin_email: email.trim().to_ascii_lowercase(),
        };
        person.validate().await?;
        Ok(person)
    }
}

/// Invites the first administrator of a firm again, because the invitation expired or went to a wrong address. The old
/// link stops working. Only while the firm has no other member: after that, its administrators send the invitations.
pub async fn invite_administrator_again(
    slug: &str,
    right_person: Option<RightPerson>,
    delivery: InviteDelivery,
) -> laravel::Result<IssuedInvite> {
    ensure_delivery(delivery)?;
    let firm = firm_of(slug).await?;
    db::transaction(async |_| {
        let pending = only_pending_member(firm.id).await?;
        let invitee = User::find_or_fail(pending.user_id).await?;
        let invite = match right_person.filter(|person| person.admin_email != invitee.email) {
            Some(person) => replace_invitee(&firm, &pending, &person).await?,
            None => {
                let origin = firm_origin(&laravel::config().app, firm.domain.as_deref());
                renew_invite(&firm, None, (pending.id, pending.revision), &origin).await?
            }
        };
        if delivery == InviteDelivery::Email {
            invite.send().await?;
        }
        Ok(invite)
    })
    .await
}

async fn firm_of(slug: &str) -> laravel::Result<Firm> {
    Firm::query()
        .filter(Firm::slug.eq(slug.trim().to_ascii_lowercase()))
        .first()
        .await?
        .ok_or_else(|| field_error("slug", "Não existe escritório com este slug."))
}

/// The one membership of a firm that nobody has entered yet.
async fn only_pending_member(firm_id: i64) -> laravel::Result<FirmUser> {
    let mut members = FirmUser::query().filter(FirmUser::firm_id.eq(firm_id)).get().await?;
    match (members.pop(), members.is_empty()) {
        (Some(member), true) if member.status == MEMBER_STATUS_INVITED && member.removed_at.is_none() => Ok(member),
        _ => Err(field_error(
            "slug",
            "Este escritório não espera o primeiro administrador. Convites são enviados em Administração → Usuários & Perfis.",
        )),
    }
}

/// Withdraws the invitation of the wrong address and invites the right one.
async fn replace_invitee(firm: &Firm, pending: &FirmUser, person: &RightPerson) -> laravel::Result<IssuedInvite> {
    cancel_invite(firm.id, None, pending.id, pending.revision).await?;
    issue_invite(InviteParams {
        firm,
        actor_user_id: None,
        name: &person.admin_name,
        email: &person.admin_email,
        profile_id: administrator_profile().await?.id,
        supervision_kind: None,
        supervisor_membership_id: None,
        base_origin: &firm_origin(&laravel::config().app, firm.domain.as_deref()),
    })
    .await
}

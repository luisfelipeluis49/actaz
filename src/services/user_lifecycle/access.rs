//! Whether an account may enter a firm at all, and what to tell its owner when it may not (#519, ADR 0062).

use laravel::db;

use crate::models::profile::{MEMBER_STATUS_INVITED, MEMBER_STATUS_SUSPENDED};
use crate::models::{FirmUser, User};

const SUSPENDED: &str = "O seu acesso ao escritório está suspenso. Para saber o motivo ou voltar a entrar, fale com um \
                         administrador do escritório.";
const INVITED: &str = "O seu acesso começa quando você aceita o convite do escritório. Abra o link do e-mail de \
                       convite ou peça um novo a um administrador do escritório.";
const ENDED: &str = "O seu acesso ao escritório terminou. Se isso não era esperado, fale com um administrador do \
                     escritório.";

/// The active membership to work in: the one of `preferred_firm_id`, else the oldest.
pub async fn membership_to_enter(user: &User, preferred_firm_id: Option<i64>) -> laravel::Result<Option<FirmUser>> {
    if user.deleted_at.is_some() {
        return Ok(None);
    }
    if let Some(firm_id) = preferred_firm_id
        && let Some(membership) = FirmUser::active_in_firm(user.id, firm_id).await?
    {
        return Ok(Some(membership));
    }
    FirmUser::active_for_user(user.id).await
}

/// Why a person without an active membership does not get in, and whom to ask. It names no firm and no reason.
///
/// Only for somebody who proved the password, and the second factor if it is on: it says that the account exists.
pub async fn why_no_access(user: &User) -> laravel::Result<&'static str> {
    if user.deleted_at.is_some() {
        return Ok(ENDED);
    }
    let statuses = db::query!("SELECT status FROM firm_user WHERE user_id = {user.id} AND removed_at IS NULL")
        .select_as::<String>()
        .await?;
    let has = |status: &str| statuses.iter().any(|own| own == status);
    Ok(if has(MEMBER_STATUS_SUSPENDED) {
        SUSPENDED
    } else if has(MEMBER_STATUS_INVITED) {
        INVITED
    } else {
        ENDED
    })
}

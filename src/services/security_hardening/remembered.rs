//! Sessions that a "remember me" cookie opened (#472, ADR 0062).
//!
//! laravel-rust opens a new session for each request that carries only the remember cookie. A logout ends one session and
//! replaces the user's remember token. A page that was still loading with the old cookie then stores one more signed-in
//! session and hands it to the browser. Such a session therefore notes its token and ends when the token is replaced.

use laravel::db;
use laravel::session::Session;
use sha2::{Digest, Sha256};

use crate::models::User;

/// Session key: SHA-256 of the remember token that opened the session. A sign-in with the password has none.
pub const REMEMBERED_BY: &str = "remembered_by";

/// True when the session is signed in: every sign-in with a form sets `current_firm_id`, and a session that the remember
/// cookie opened has [`REMEMBERED_BY`].
pub fn is_signed_in(session: &Session) -> bool {
    session.exists(REMEMBERED_BY) || session.exists("current_firm_id")
}

/// True when an active firm of this person limits the idle time or the age of a session (#476).
///
/// A remember cookie says nothing about how long the person was away, and the session row that knew it is deleted after
/// `SESSION_LIFETIME`. So with a limit in any of the firms, the cookie does not replace the password.
pub async fn a_firm_limits_sessions(user_id: i64) -> laravel::Result<bool> {
    let limited = db::query!(
        "SELECT 1 FROM firm_security_policies fsp
         JOIN firm_user fu ON fu.firm_id = fsp.firm_id
         WHERE fu.user_id = {user_id} AND fu.active = true AND fu.status = 'ativo' AND fu.removed_at IS NULL
           AND (fsp.idle_timeout_minutes > 0 OR fsp.max_session_age_hours > 0)
         LIMIT 1"
    )
    .scalar::<i32>()
    .await?;
    Ok(limited.is_some())
}

fn token_digest(user: &User) -> Option<String> {
    let token = user.remember_token.as_ref()?;
    Some(hex::encode(Sha256::digest(token.as_str())))
}

/// Notes the remember token on a session that a remember cookie opened.
///
/// Runs where a request loads its user for the first time, before anything can answer: a session that is stored without
/// the note would take the token of its next request, which after a logout is the new one. `user` must be the user that
/// this request was signed in with.
pub fn note_remember_token(session: &Session, user: &User) {
    if is_signed_in(session) {
        return;
    }
    if let Some(token) = token_digest(user) {
        session.put(REMEMBERED_BY, token);
    }
}

/// True when a remember cookie opened this session and its token was replaced since.
pub fn outlived_its_remember_token(session: &Session, user: &User) -> bool {
    session
        .get::<String>(REMEMBERED_BY)
        .is_some_and(|opened_by| token_digest(user) != Some(opened_by))
}

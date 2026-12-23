//! Sessions that a "remember me" cookie opened (#472, ADR 0062).
//!
//! laravel-rust opens a new session for each request that carries only the remember cookie. A logout ends one session and
//! replaces the user's remember token. A page that was still loading with the old cookie then stores one more signed-in
//! session and hands it to the browser. Such a session therefore notes its token and ends when the token is replaced.

use laravel::session::Session;
use sha2::{Digest, Sha256};

use crate::models::User;

/// Session key: SHA-256 of the remember token that opened the session. A sign-in with the password has none.
pub const REMEMBERED_BY: &str = "remembered_by";

fn token_digest(user: &User) -> Option<String> {
    let token = user.remember_token.as_ref()?;
    Some(hex::encode(Sha256::digest(token.as_str())))
}

/// Notes the remember token on a session that a remember cookie opened.
///
/// Runs where a request loads its user for the first time, before anything can answer: a session that is stored without
/// the note would take the token of its next request, which after a logout is the new one. `user` must be the user that
/// this request was signed in with.
///
/// Every sign-in with a form sets `current_firm_id`, so a session without it came from the remember cookie.
pub fn note_remember_token(session: &Session, user: &User) {
    if session.exists(REMEMBERED_BY) || session.exists("current_firm_id") {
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

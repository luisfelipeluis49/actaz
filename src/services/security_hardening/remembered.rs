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

/// True when a remember cookie opened this session and its token was replaced since. A session seen for the first time
/// gets its note here; `user` must be the user that this request was signed in with.
///
/// Every sign-in with a form sets `current_firm_id`, so a session without it came from the remember cookie.
pub fn outlived_its_remember_token(session: &Session, user: &User) -> bool {
    let current = token_digest(user);
    if let Some(opened_by) = session.get::<String>(REMEMBERED_BY) {
        return current != Some(opened_by);
    }
    if !session.exists("current_firm_id")
        && let Some(token) = current
    {
        session.put(REMEMBERED_BY, token);
    }
    false
}

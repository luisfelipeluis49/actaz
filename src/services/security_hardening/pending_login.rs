//! A login that passed the password step and waits for the code of the second factor (#476, ADR 0062).
//!
//! Such a session has no user yet, so a password change, which ends the user's sessions, does not reach it. It keeps a
//! digest of the password it was started with instead.

use laravel::session::Session;
use sha2::{Digest, Sha256};

use crate::models::User;

/// Session key: SHA-256 of the stored password hash at the password step.
pub const PENDING_PASSWORD: &str = "pending_2fa_password";

fn password_digest(user: &User) -> String {
    hex::encode(Sha256::digest(user.password.as_str()))
}

/// Notes the password that the waiting login was started with.
pub fn note_password(session: &Session, user: &User) {
    session.put(PENDING_PASSWORD, password_digest(user));
}

/// True when the password was changed after the password step, or when the waiting login has no note of it.
pub fn password_changed_since(session: &Session, user: &User) -> bool {
    session.get::<String>(PENDING_PASSWORD) != Some(password_digest(user))
}

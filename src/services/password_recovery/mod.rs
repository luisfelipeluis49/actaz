//! "Esqueci minha senha" of the staff (#519, ADR 0062).
//!
//! The token comes from the password broker of laravel-rust: random, kept in the cache only as a keyed hash, good for
//! one use and 60 minutes, and replaced by the next one. This module adds what the broker does not know: who may have a
//! link, at which address, how often, and what ends with the old password.

mod link;
mod reset;

pub use link::{may_ask, send_link};
pub use reset::{NewPassword, reset};

use laravel::db;
use laravel::time::ToSpan;

use crate::services::mail_outbox::CATEGORY_PASSWORD_RESET;

/// How long a link works. The broker decides it; the e-mail says it.
pub const LINK_MINUTES: i64 = 60;

/// The form in which accounts store an address. The broker binds a token to the exact text.
pub fn normalize_email(email: &str) -> String {
    email.trim().to_lowercase()
}

/// Deletes the e-mails with a link after a day, sent or not; returns how many. The token itself leaves the cache by its
/// own end date.
pub async fn sweep_expired() -> laravel::Result<u64> {
    let cutoff = laravel::now().timestamp() - 24.hours();
    db::query!("DELETE FROM mail_outbox WHERE category = {CATEGORY_PASSWORD_RESET} AND created_at < {cutoff}")
        .delete()
        .await
}

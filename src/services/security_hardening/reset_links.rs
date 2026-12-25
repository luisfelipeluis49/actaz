//! The end of an open "Esqueci minha senha" link (#519, ADR 0062).

use laravel::cache;

/// Makes the link that was sent to this person worthless. Without an open link it does nothing.
///
/// laravel-rust has no call for this, so it names the cache key of the broker; `tests/password_recovery` fails if a
/// new version moves it. A reset that has already checked its link is refused too: the broker lets only the request go
/// on that deletes this entry.
pub async fn end_reset_link(user_id: i64) -> laravel::Result<()> {
    cache::forget(&format!("password_reset:web:{user_id}")).await?;
    Ok(())
}

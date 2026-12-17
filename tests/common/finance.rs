//! Lookups shared by the finance tests: seeded users, memberships and categories.

use app::models::User;
use laravel::db::query;

/// A key an app has to read as "previous" in the key-rotation tests.
pub const OLD_KEY: &str = "fin-prev-key-1234567890123456789";

/// The seeded demo user whose e-mail starts with `login`.
pub async fn user(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

pub use super::members::member as member_id;

pub async fn category(firm_id: i64, code: &str) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code={code}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

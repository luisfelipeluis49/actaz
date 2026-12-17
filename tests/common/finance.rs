//! Seeded finance rows shared by the finance tests.

use laravel::db::query;

/// The id of a seeded finance category of `firm_id`.
pub async fn category_id(firm_id: i64, code: &str) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM finance_categories WHERE firm_id = {firm_id} AND code = {code}")
            .scalar::<i64>()
            .await?
            .expect("seeded finance category"),
    )
}

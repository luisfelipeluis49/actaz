use laravel::db::query;

/// The `firm_user` id of a seeded membership.
pub async fn member(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
            .scalar::<i64>()
            .await?
            .expect("seeded membership"),
    )
}

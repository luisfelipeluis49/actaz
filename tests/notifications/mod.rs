mod client_activity;
mod events_and_sweeps;
mod isolation_and_http;
mod preferences_and_outbox;
mod sealed_and_privacy;
mod unreadable;

use app::models::{Firm, LegalCase, User};
use app::services::notifications;
use laravel::db;
use laravel::model::create;

pub async fn set_delivery_mode(firm_id: i64, user_id: i64, mode: &str) -> laravel::Result<()> {
    let mut prefs = notifications::preferences_for_user(firm_id, user_id).await?;
    prefs.delivery_mode = mode.to_string();
    notifications::upsert_preferences(firm_id, user_id, &prefs).await?;
    Ok(())
}

pub async fn create_unsealed_case(firm: &Firm, responsible: &User, title: &str) -> laravel::Result<LegalCase> {
    create!(LegalCase {
        firm_id: firm.id,
        responsible_user_id: Some(responsible.id),
        title: title.to_string(),
        status: "active".to_string(),
        confidentiality_level: "normal".to_string(),
    })
    .await
}

pub async fn outbox_count_for_user(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT COUNT(*) FROM mail_outbox WHERE firm_id = {firm_id} AND recipient_user_id = {user_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
    )
}

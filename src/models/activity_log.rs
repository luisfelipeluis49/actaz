use laravel::model::{create, model};
use laravel::time::Timestamp;

#[model(table = "activity_log")]
pub struct ActivityLog {
    pub id: i64,
    pub firm_id: Option<i64>,
    pub user_id: Option<i64>,
    pub action: String,
    pub subject_type: Option<String>,
    pub subject_id: Option<i64>,
    #[default]
    pub subject_key: Option<String>,
    #[default]
    pub metadata: serde_json::Value,
    pub created_at: Timestamp,
}

pub async fn record_activity(
    firm_id: Option<i64>,
    user_id: Option<i64>,
    action: &str,
    subject_type: Option<&str>,
    subject_id: Option<i64>,
    metadata: serde_json::Value,
) -> laravel::Result<ActivityLog> {
    create!(ActivityLog {
        firm_id,
        user_id,
        action: action.to_string(),
        subject_type: subject_type.map(ToString::to_string),
        subject_id,
        subject_key: None,
        metadata,
        created_at: laravel::now().timestamp(),
    })
    .await
}

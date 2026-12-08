use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "sod_overrides")]
pub struct SodOverride {
    pub id: i64,
    pub firm_id: i64,
    pub rule_key: String,
    pub justification: String,
    pub relaxed_by_user_id: i64,
    pub relaxed_at: Timestamp,
    pub revoked_at: Option<Timestamp>,
    pub revoked_by_user_id: Option<i64>,
}

#[model(table = "access_reviews")]
pub struct AccessReview {
    pub id: i64,
    pub firm_id: i64,
    pub reviewed_by_user_id: i64,
    pub reviewed_at: Timestamp,
    pub member_count: i32,
    pub dormant_count: i32,
    pub over_privileged_count: i32,
    pub notes: Option<String>,
}

use laravel::auth::policy;
use laravel::model::model;

use super::{User, proposal::profile_name};

#[model]
pub struct SeccionalFeeMinimum {
    pub id: i64,
    pub firm_id: i64,
    pub uf: String,
    pub service: String,
    pub practice_area: Option<String>,
    pub minimum_cents: i64,
    pub currency: String,
}

pub struct SeccionalFeeMinimumPolicy;

#[policy]
impl SeccionalFeeMinimumPolicy {
    pub async fn manage(user: &User, firm_id: i64) -> bool {
        profile_name(user, firm_id).await.as_deref() == Some("Administrator")
    }
}

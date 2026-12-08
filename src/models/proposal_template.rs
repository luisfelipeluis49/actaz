use laravel::auth::policy;
use laravel::model::model;

use super::{User, proposal::profile_name};

#[model]
pub struct ProposalTemplate {
    pub id: i64,
    pub firm_id: i64,
    pub name: String,
    pub practice_area: Option<String>,
    pub currency: String,
    #[serde(skip)]
    pub defaults: String,
}

pub struct ProposalTemplatePolicy;

#[policy]
impl ProposalTemplatePolicy {
    pub async fn manage(user: &User, firm_id: i64) -> bool {
        profile_name(user, firm_id).await.as_deref() == Some("Administrator")
    }
}

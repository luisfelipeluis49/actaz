use laravel::auth::policy;
use laravel::model::model;

use crate::models::{FirmUser, Profile, User};

#[model]
pub struct FunnelStage {
    pub id: i64,
    pub firm_id: i64,
    pub name: String,
    pub position: i32,
    pub kind: String,
    #[default]
    pub lawyer_only: bool,
}

pub struct FunnelStagePolicy;

#[policy]
impl FunnelStagePolicy {
    pub async fn manage(user: &User, firm_id: i64) -> bool {
        let Ok(Some(member)) = FirmUser::active_in_firm(user.id, firm_id).await else {
            return false;
        };
        matches!(Profile::find(member.profile_id).await, Ok(Some(profile)) if profile.name == "Administrator")
            && FirmUser::user_has_permission(user.id, firm_id, "crm.funnel.manage")
                .await
                .unwrap_or(false)
    }
}

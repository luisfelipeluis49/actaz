use laravel::auth::policy;

use super::{FirmUser, Profile, User};

pub struct FinancePolicy;

#[policy]
impl FinancePolicy {
    pub async fn view(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, "finance.view")
            .await
            .unwrap_or(false)
    }

    pub async fn manage(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, "finance.manage")
            .await
            .unwrap_or(false)
    }

    pub async fn view_book(user: &User, firm_id: i64) -> bool {
        let Ok(Some(member)) = FirmUser::active_in_firm(user.id, firm_id).await else {
            return false;
        };
        matches!(Profile::find(member.profile_id).await, Ok(Some(profile)) if profile.name == "Administrator")
    }

    pub async fn administer_accounts(user: &User, firm_id: i64) -> bool {
        let Ok(Some(member)) = FirmUser::active_in_firm(user.id, firm_id).await else {
            return false;
        };
        matches!(Profile::find(member.profile_id).await, Ok(Some(profile)) if profile.name == "Administrator")
    }
}

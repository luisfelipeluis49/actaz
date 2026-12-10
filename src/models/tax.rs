//! Taxes module (#72, ADR 0072): who may see and who may change the tax profile and conferir a month.

use laravel::auth::policy;

use crate::models::FirmUser;

pub const VIEW_PERMISSION: &str = "impostos.ver";
pub const MANAGE_PERMISSION: &str = "impostos.gerir";

pub struct TaxPolicy;

#[policy]
impl TaxPolicy {
    /// The monthly apuração, its snapshots and the CSV (the CSV also needs the export permission).
    pub async fn view(user: &crate::models::User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, VIEW_PERMISSION)
            .await
            .unwrap_or(false)
    }

    /// The tax profile and marking a month "conferido".
    pub async fn manage(user: &crate::models::User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, MANAGE_PERMISSION)
            .await
            .unwrap_or(false)
    }
}

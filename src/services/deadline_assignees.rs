//! Who may be responsible for a deadline (#519), and who hears about one that has nobody: one rule for every place that
//! asks. An active member who may work on deadlines (`law.cases.manage`) and may see the case.

use laravel::db;

use crate::models::deadline_workflow::MANAGE_PERMISSION;
use crate::models::{FirmUser, LegalCase};

const VIEW_PERMISSION: &str = "law.cases.view";
const ADMIN_PERMISSION: &str = "adm.users.manage";

/// Whether this member could do the work of a deadline of this case.
pub async fn can_take(user_id: i64, firm_id: i64, legal_case_id: i64) -> laravel::Result<bool> {
    Ok(may_work(user_id, firm_id).await? && LegalCase::can_view_id(user_id, firm_id, Some(legal_case_id)).await?)
}

async fn may_work(user_id: i64, firm_id: i64) -> laravel::Result<bool> {
    Ok(
        FirmUser::user_has_permission(user_id, firm_id, MANAGE_PERMISSION).await?
            && FirmUser::user_has_permission(user_id, firm_id, VIEW_PERMISSION).await?,
    )
}

/// `person` while they see the case, else its lawyer, else the administrators, else anyone who works on cases. Never
/// nobody while someone may see the case.
pub async fn who_hears(person: Option<i64>, legal_case: &LegalCase) -> laravel::Result<Vec<i64>> {
    for user_id in [person, legal_case.responsible_user_id].into_iter().flatten() {
        if sees(user_id, legal_case).await? {
            return Ok(vec![user_id]);
        }
    }
    for permission in [ADMIN_PERMISSION, MANAGE_PERMISSION] {
        let mut people = Vec::new();
        for user_id in members_with(legal_case.firm_id, permission).await? {
            if sees(user_id, legal_case).await? {
                people.push(user_id);
            }
        }
        if !people.is_empty() {
            return Ok(people);
        }
    }
    Ok(Vec::new())
}

async fn sees(user_id: i64, legal_case: &LegalCase) -> laravel::Result<bool> {
    Ok(FirmUser::active_in_firm(user_id, legal_case.firm_id).await?.is_some()
        && LegalCase::can_view_id(user_id, legal_case.firm_id, Some(legal_case.id)).await?)
}

/// The firm's active members whose profile holds `permission`, by name.
async fn members_with(firm_id: i64, permission: &str) -> laravel::Result<Vec<i64>> {
    db::query!(
        "SELECT fu.user_id
         FROM firm_user fu
         JOIN users u ON u.id = fu.user_id
         WHERE fu.firm_id = {firm_id} AND fu.active = true AND fu.status = 'ativo' AND fu.removed_at IS NULL
           AND EXISTS (SELECT 1 FROM profile_permission pp JOIN permissions p ON p.id = pp.permission_id
                       WHERE pp.profile_id = fu.profile_id AND p.key = {permission})
         ORDER BY lower(u.name), u.id"
    )
    .select_as::<i64>()
    .await
}

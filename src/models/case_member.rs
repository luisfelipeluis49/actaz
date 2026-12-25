use laravel::auth::policy;
use laravel::model::{create, model};
use laravel::time::Timestamp;

use crate::models::{FirmUser, LegalCase, LegalCasePolicy, User, VIEW_CASES_PERMISSION};

/// A person named on a restricted case: the allow-list of a sealed one (Art. 189 §1 CPC, #28), managed with
/// `law.cases.sealed.manage`, or the team of a confidential one (#519), managed by `LegalCasePolicy::manage_access`.
#[model]
pub struct CaseMember {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: i64,
    pub user_id: i64,
    pub added_by_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct CaseMemberPolicy;

/// Editing the allow-list needs `law.cases.sealed.manage` and being able to see the case (handlers load it with
/// `LegalCase::find_visible` first, so non-members get 404).
#[policy]
impl CaseMemberPolicy {
    pub async fn manage(user: &User, legal_case: &LegalCase) -> bool {
        LegalCasePolicy::manage_sealed(user, legal_case.firm_id).await
            && LegalCase::can_view(user.id, legal_case).await.unwrap_or(false)
    }
}

impl CaseMember {
    /// Adds the user to the case's allow-list. `false` when they were on it already.
    pub async fn add(
        firm_id: i64,
        legal_case_id: i64,
        user_id: i64,
        added_by_id: Option<i64>,
    ) -> laravel::Result<bool> {
        if Self::is_member(legal_case_id, user_id).await? {
            return Ok(false);
        }
        create!(CaseMember {
            firm_id,
            legal_case_id,
            user_id,
            added_by_id,
        })
        .await?;
        Ok(true)
    }

    pub async fn is_member(legal_case_id: i64, user_id: i64) -> laravel::Result<bool> {
        CaseMember::query()
            .filter(CaseMember::legal_case_id.eq(legal_case_id) & CaseMember::user_id.eq(user_id))
            .exists()
            .await
    }

    pub async fn for_case(legal_case_id: i64) -> laravel::Result<Vec<CaseMember>> {
        CaseMember::query()
            .filter(CaseMember::legal_case_id.eq(legal_case_id))
            .order_by(CaseMember::id.asc())
            .get()
            .await
    }

    /// Who sees a confidential case because of the case itself: its responsible lawyer and its team, without the people
    /// who are suspended, have left or may not see cases. An administrator, who sees every case, does not count.
    pub async fn with_access(legal_case: &LegalCase) -> laravel::Result<Vec<i64>> {
        let team = Self::for_case(legal_case.id).await?;
        let known = FirmUser::active_with_permission(legal_case.firm_id, VIEW_CASES_PERMISSION).await?;
        let named = |id: i64| legal_case.responsible_user_id == Some(id) || team.iter().any(|m| m.user_id == id);
        Ok(known.into_iter().map(|(id, _)| id).filter(|id| named(*id)).collect())
    }
}

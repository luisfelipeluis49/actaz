use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;

use super::{FirmUser, User};

#[model]
pub struct FinanceBudget {
    pub id: i64,
    pub firm_id: i64,
    pub year: i16,
    pub created_by: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct FinanceBudgetLine {
    pub id: i64,
    pub firm_id: i64,
    pub budget_id: i64,
    pub category_id: i64,
    pub month: i16,
    pub planned_cents: i64,
}

pub struct FinanceBudgetPolicy;

#[policy]
impl FinanceBudgetPolicy {
    pub async fn view(user: &User, budget: &FinanceBudget) -> bool {
        FirmUser::user_has_permission(user.id, budget.firm_id, "finance.view")
            .await
            .unwrap_or(false)
    }

    pub async fn manage(user: &User, budget: &FinanceBudget) -> bool {
        FirmUser::user_has_permission(user.id, budget.firm_id, "finance.manage")
            .await
            .unwrap_or(false)
    }
}

pub struct FinanceBudgetLinePolicy;

#[policy]
impl FinanceBudgetLinePolicy {
    pub async fn view(user: &User, line: &FinanceBudgetLine) -> bool {
        FirmUser::user_has_permission(user.id, line.firm_id, "finance.view")
            .await
            .unwrap_or(false)
    }

    pub async fn manage(user: &User, line: &FinanceBudgetLine) -> bool {
        FirmUser::user_has_permission(user.id, line.firm_id, "finance.manage")
            .await
            .unwrap_or(false)
    }
}

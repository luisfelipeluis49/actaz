use laravel::auth::policy;
use laravel::model::model;
use laravel::time::{Timestamp, civil};

use crate::models::{FirmUser, User};

#[model]
pub struct CaseExpense {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: i64,
    pub incurred_on: civil::Date,
    pub amount_cents: i64,
    pub category_id: i64,
    #[serde(skip)]
    pub description_encrypted: String,
    #[serde(skip)]
    pub supplier_encrypted: Option<String>,
    pub reimbursable: bool,
    pub funding_state: String,
    pub status: String,
    pub paid_on: Option<civil::Date>,
    #[serde(skip)]
    pub cancellation_reason_encrypted: Option<String>,
    pub created_by: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "case_expense_receipts")]
pub struct CaseExpenseReceipt {
    pub id: i64,
    pub firm_id: i64,
    pub expense_id: i64,
    #[serde(skip)]
    pub storage_key: String,
    pub sha256: String,
    pub size_bytes: i64,
    pub mime_type: String,
    #[serde(skip)]
    pub original_name_encrypted: String,
    #[serde(skip)]
    pub data_key_encrypted: String,
    pub created_at: Timestamp,
}

pub struct CaseExpensePolicy;

#[policy]
impl CaseExpensePolicy {
    pub async fn view(user: &User, expense: &CaseExpense) -> bool {
        FirmUser::user_has_permission(user.id, expense.firm_id, "expense.log")
            .await
            .unwrap_or(false)
    }

    pub async fn log(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, "expense.log")
            .await
            .unwrap_or(false)
    }
}

pub struct CaseExpenseReceiptPolicy;

#[policy]
impl CaseExpenseReceiptPolicy {
    pub async fn view(user: &User, receipt: &CaseExpenseReceipt) -> bool {
        FirmUser::user_has_permission(user.id, receipt.firm_id, "expense.log")
            .await
            .unwrap_or(false)
    }
}

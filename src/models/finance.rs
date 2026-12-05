use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;

use civil::Date;

use super::{FirmUser, Profile, User};

#[model(table = "bank_statement_imports")]
pub struct BankStatementImport {
    pub id: i64,
    pub firm_id: i64,
    pub account_id: i64,
    pub period_from: Date,
    pub period_to: Date,
    pub file_kind: String,
    pub line_count: i32,
    pub closing_balance_cents: Option<i64>,
    pub created_by: i64,
    pub created_at: Timestamp,
}

#[model(table = "bank_statement_lines")]
pub struct BankStatementLine {
    pub id: i64,
    pub firm_id: i64,
    pub import_id: i64,
    pub account_id: i64,
    pub posted_on: Date,
    pub amount_cents: i64,
    #[serde(skip)]
    pub bank_txn_id: String,
    #[serde(skip)]
    pub memo_encrypted: String,
    pub status: String,
    pub ignored_reason: Option<String>,
    pub created_at: Timestamp,
}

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

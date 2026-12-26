//! Case expenses and reimbursement operations for finance legal rules 9, 10, 17 and 22.
use laravel::db::FromRow;
use serde::Serialize;

use crate::support::lenient_encrypted::LenientEncrypted;

mod difference;
mod helpers;
mod opponent;
mod queries;
mod receipts;
mod reimbursement;
mod settlement;
mod write;
mod write_cancel;

pub use difference::{ShownDifference, bill_difference, give_up_difference};
pub use opponent::opponent_reimbursement;
pub use queries::{has_active_payment_entry, list, list_unbilled_reimbursable, one, unbilled_reimbursable_by_case};
pub use receipts::{
    delete_receipt, download_receipt, receipt_content_disposition, receipt_mime, receipt_size_valid, receipts,
    retry_receipt_storage_deletions, rotate_encrypted_fields, store_receipt,
};
pub use reimbursement::request_reimbursement;
pub(crate) use settlement::{
    UndoneRefund, allocate_settlement_tx, lock_title_expenses_tx, reopen_refunded_expense_tx,
    restore_client_fund_expense_tx, settle_client_fund_expense_tx, sync_title_lifecycle_tx,
};
pub use write::{create, update};
pub use write_cancel::cancel;

#[derive(Debug, Serialize)]
pub struct Expense {
    pub id: i64,
    pub legal_case_id: Option<i64>,
    pub case_reference: String,
    pub contact_id: Option<i64>,
    pub contact_name: Option<String>,
    pub incurred_on: String,
    pub amount_cents: String,
    pub opponent_reimbursed_cents: String,
    pub category_id: i64,
    pub category_name: String,
    pub description: String,
    pub supplier: Option<String>,
    /// No key opens the description or the supplier. The form shows an empty field, and saving that keeps the text.
    pub description_unreadable: bool,
    pub supplier_unreadable: bool,
    pub reimbursable: bool,
    pub funding_state: String,
    pub status: String,
    pub paid_on: Option<String>,
    pub receipt_count: i64,
    pub reimbursement_title_id: Option<i64>,
    pub receipts: Vec<Receipt>,
}

#[derive(Debug, Serialize)]
pub struct Receipt {
    pub id: i64,
    pub original_name: String,
    pub sha256: String,
    pub size_bytes: i64,
    pub mime_type: String,
}

#[derive(Debug, Serialize)]
pub struct ExpensePage {
    pub items: Vec<Expense>,
    pub page: u32,
    pub per_page: u32,
    pub total: i64,
    pub total_cents: String,
}

#[derive(FromRow)]
struct StoredExpense {
    id: i64,
    legal_case_id: i64,
    case_reference: String,
    contact_id: Option<i64>,
    contact_name: Option<String>,
    incurred_on: String,
    amount_cents: i64,
    opponent_reimbursed_cents: i64,
    category_id: i64,
    category_name: String,
    description: LenientEncrypted<String>,
    supplier: LenientEncrypted<String>,
    reimbursable: bool,
    funding_state: String,
    status: String,
    paid_on: Option<String>,
    receipt_count: i64,
    reimbursement_title_id: Option<i64>,
}

#[derive(FromRow)]
struct StoredReceipt {
    id: i64,
    original_name: LenientEncrypted<String>,
    sha256: String,
    size_bytes: i64,
    mime_type: String,
    storage_key: String,
    data_key_encrypted: LenientEncrypted<String>,
}

pub struct NewExpense<'a> {
    pub legal_case_id: i64,
    pub incurred_on: &'a str,
    pub amount_cents: i64,
    pub category_id: i64,
    pub description: &'a str,
    pub supplier: Option<&'a str>,
    pub reimbursable: bool,
    pub funding_state: &'a str,
    pub paid_on: Option<&'a str>,
    pub payment_account_id: Option<i64>,
    pub created_by: i64,
    pub audit_user_id: i64,
}

const RECEIPT_MAX_BYTES: usize = 10 * 1024 * 1024;

const RECEIPT_CIPHERTEXT_LIMIT: u64 = 30 * 1024 * 1024;

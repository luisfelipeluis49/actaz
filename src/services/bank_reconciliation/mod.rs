//! Bank statement parsing and reconciliation operations for issue #49.
use laravel::db::FromRow;
use serde::Serialize;

use crate::support::lenient_encrypted::LenientEncrypted;

mod actions;
mod csv_layout;
mod helpers;
mod import;
mod lines;
mod ofx;
mod parse;
mod summary;

pub use actions::{LineCategory, confirm_match, create_from_line, ignore_line, unmatch};
pub use csv_layout::CsvFaults;
pub use import::import_statement;
pub use lines::{reconciliation_entry, statement_lines, statement_lines_page};
pub use parse::{has_multiple_statement_accounts, parse_statement};
pub use summary::{PendingAccount, pending_by_account, rotate_memos, summary};

pub const MAX_FILE_BYTES: usize = 2 * 1024 * 1024;

pub const MAX_STATEMENT_LINES: usize = 5_000;

#[derive(Clone, Copy, Debug)]
pub struct StatementParseError;

/// Why an uploaded statement was refused. An OFX file is written by the bank, so it gets no line by line answer.
#[derive(Debug)]
pub enum StatementError {
    Ofx,
    Csv(CsvFaults),
}

impl From<StatementParseError> for StatementError {
    fn from(_: StatementParseError) -> Self {
        Self::Ofx
    }
}

impl From<CsvFaults> for StatementError {
    fn from(faults: CsvFaults) -> Self {
        Self::Csv(faults)
    }
}

#[derive(Clone, Debug)]
pub struct StatementLine {
    pub posted_on: String,
    pub amount_cents: i64,
    pub bank_txn_id: String,
    pub memo: String,
}

#[derive(Debug)]
pub struct ParsedStatement {
    pub file_kind: &'static str,
    pub period_from: String,
    pub period_to: String,
    pub closing_balance_cents: Option<i64>,
    pub closing_balance_date: Option<String>,
    pub currency: String,
    pub bank_account_id: Option<String>,
    pub lines: Vec<StatementLine>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct ImportResult {
    pub import_id: i64,
    pub imported: i64,
    pub skipped: i64,
}

#[derive(Debug, Serialize)]
pub struct StatementLineView {
    pub id: i64,
    pub posted_on: String,
    pub amount_cents: String,
    pub memo: String,
    pub status: String,
    pub ignored_reason: Option<String>,
    pub suggestions: Vec<Suggestion>,
    pub matched_entry_id: Option<i64>,
    pub matched_entry_description: Option<String>,
    pub matched_entry_case_reference: Option<String>,
    pub matched_entry_legal_case_id: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct StatementLinePage {
    pub lines: Vec<StatementLineView>,
    pub page: i64,
    pub last_page: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Suggestion {
    pub entry_id: i64,
    pub occurred_on: String,
    /// The day of the payment, when the provider told it and the entry was booked later.
    pub paid_on: Option<String>,
    pub amount_cents: String,
    pub direction: String,
    pub description: String,
    pub date_distance: i32,
    pub legal_case_id: Option<i64>,
    pub case_reference: Option<String>,
}

const ENTRIES: &str = "finance_entries";
const STATEMENT_LINES: &str = "bank_statement_lines";

#[derive(FromRow)]
struct StoredSuggestion {
    entry_id: i64,
    occurred_on: String,
    paid_on: Option<String>,
    amount_cents: String,
    direction: String,
    description: LenientEncrypted<String>,
    date_distance: i32,
    legal_case_id: Option<i64>,
}

#[derive(FromRow)]
struct StoredStatementLine {
    id: i64,
    posted_on: String,
    amount_cents: i64,
    memo_encrypted: LenientEncrypted<String>,
    status: String,
    ignored_reason: Option<String>,
    matched_entry_id: Option<i64>,
    matched_description: LenientEncrypted<String>,
    matched_legal_case_id: Option<i64>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct Summary {
    pub ledger_balance_cents: String,
    pub statement_ledger_balance_cents: Option<String>,
    pub statement_balance_cents: Option<String>,
    pub statement_balance_date: Option<String>,
    pub difference_cents: Option<String>,
    pub pending_count: i64,
    pub reconciled_count: i64,
    pub ignored_count: i64,
    pub unmatched_entry_count: i64,
}

#[derive(Debug, Serialize)]
pub struct ReconciliationEntry {
    pub id: i64,
    pub account_id: i64,
    pub category_id: i64,
    pub amount_cents: String,
    pub direction: String,
    pub occurred_on: String,
    pub description: String,
    pub reverses_entry_id: Option<i64>,
    pub legal_case_id: Option<i64>,
    pub case_reference: Option<String>,
}

#[derive(FromRow)]
struct StoredReconciliationEntry {
    id: i64,
    account_id: i64,
    category_id: i64,
    amount_cents: String,
    direction: String,
    occurred_on: String,
    description: LenientEncrypted<String>,
    reverses_entry_id: Option<i64>,
    legal_case_id: Option<i64>,
}

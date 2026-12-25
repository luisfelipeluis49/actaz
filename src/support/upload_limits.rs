//! The upload limits the page is told. A validation rule takes only a literal number; `tests/upload_limits.rs` keeps
//! the two equal.

/// A receipt of a case expense.
pub const EXPENSE_RECEIPT_KILOBYTES: u64 = 10 * 1024;
/// The XML of an NFS-e.
pub const INVOICE_XML_KILOBYTES: u64 = 1024;
/// A bank statement.
pub const BANK_STATEMENT_KILOBYTES: u64 = 2048;

//! Finance, timesheets and taxes. The same modules as in `tests/main.rs`: `cargo test --test finance <file>::`.

#[allow(dead_code, unused_imports, reason = "each area uses part of the shared helpers")]
#[path = "../common/mod.rs"]
mod common;

#[path = "../finance_books/mod.rs"]
mod finance_books;
#[path = "../finance_case_fees/mod.rs"]
mod finance_case_fees;
#[path = "../finance_cashflow/mod.rs"]
mod finance_cashflow;
#[path = "../finance_charges/mod.rs"]
mod finance_charges;
#[path = "../finance_client_funds/mod.rs"]
mod finance_client_funds;
#[path = "../finance_core/mod.rs"]
mod finance_core;
#[path = "../finance_expenses/mod.rs"]
mod finance_expenses;
#[path = "../finance_invoicing/mod.rs"]
mod finance_invoicing;
#[path = "../finance_pages/mod.rs"]
mod finance_pages;
#[path = "../finance_payables/mod.rs"]
mod finance_payables;
#[path = "../finance_reason_migration.rs"]
mod finance_reason_migration;
#[path = "../finance_reconciliation/mod.rs"]
mod finance_reconciliation;
#[path = "../month_closing/mod.rs"]
mod month_closing;
#[path = "../taxes/mod.rs"]
mod taxes;
#[path = "../timesheets/mod.rs"]
mod timesheets;
#[path = "../upload_limits.rs"]
mod upload_limits;

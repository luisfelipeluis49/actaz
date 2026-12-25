//! The browser refuses a file with the limit the server shares (#519), and the server with the literal of its
//! validation rule, which cannot be a constant. This keeps the two the same number.

use app::support::upload_limits::{BANK_STATEMENT_KILOBYTES, EXPENSE_RECEIPT_KILOBYTES, INVOICE_XML_KILOBYTES};

#[test]
fn the_browser_is_told_the_limits_the_rules_use() {
    let rules = [
        (
            include_str!("../src/http/handlers/erp/expenses/mod.rs"),
            EXPENSE_RECEIPT_KILOBYTES,
        ),
        (
            include_str!("../src/http/handlers/erp/finance/reconciliation.rs"),
            BANK_STATEMENT_KILOBYTES,
        ),
        (
            include_str!("../src/http/handlers/erp/invoicing/lifecycle.rs"),
            INVOICE_XML_KILOBYTES,
        ),
    ];
    for (source, kilobytes) in rules {
        assert!(
            source.contains(&format!("max_kilobytes({kilobytes})")),
            "{kilobytes} KB is not the rule"
        );
    }
}

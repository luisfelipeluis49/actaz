//! The publications inbox: which publications a user sees under each filter, and the page of one of them.

use crate::models::publication::{
    PENDING_STATUSES, STATUS_DISMISSED, STATUS_MATCHED, STATUS_PROCESSED, STATUS_UNMATCHED,
};
use crate::models::{LegalCase, Publication};

/// Inbox filters, in tab order. See `docs/domain/publications.md`, "Inbox filters".
pub const FILTERS: &[&str] = &[
    "pending",
    "new",
    "matched",
    "unmatched",
    "dismissed",
    "processed",
    "all",
];

pub fn show_path(id: i64) -> String {
    format!("/erp/juridico/publicacoes/{id}")
}

/// Firm scope, cases visible to the user only, then the inbox filter (one of [`FILTERS`]). Início uses it too (#392).
pub fn scope(user_id: i64, firm_id: i64, filter: &str) -> laravel::db::Condition {
    let mut condition = Publication::firm_id.eq(firm_id)
        & (Publication::legal_case_id.is_null()
            | Publication::legal_case_id.is_in(LegalCase::visible_ids(user_id, firm_id)));

    match filter {
        "pending" => condition &= Publication::status.is_in(PENDING_STATUSES.iter().copied()),
        "new" => {
            condition &= Publication::status.is_in(PENDING_STATUSES.iter().copied()) & Publication::seen_at.is_null()
        }
        "matched" => condition &= Publication::status.eq(STATUS_MATCHED),
        "unmatched" => condition &= Publication::status.eq(STATUS_UNMATCHED),
        "dismissed" => condition &= Publication::status.eq(STATUS_DISMISSED),
        "processed" => condition &= Publication::status.eq(STATUS_PROCESSED),
        _ => {}
    }

    condition
}

//! The attempts of a package and every number a court answered in them (#457).

use laravel::time::Timestamp;
use serde::Serialize;

use super::load_user_names;
use crate::models::{FilingAttempt, FilingPackage};
use crate::services::court_filing::{court_time_of, other_court_numbers};

#[derive(Serialize)]
pub(super) struct AttemptView {
    id: i64,
    filer_channel: String,
    actor_user_id: Option<i64>,
    actor_name: Option<String>,
    status: String,
    error_code: Option<String>,
    receipt_sha256: Option<String>,
    court_numbers: Vec<String>,
    court_filed_at: Option<Timestamp>,
    created_at: Timestamp,
}

pub(super) struct PackageAttempts {
    pub views: Vec<AttemptView>,
    pub other_court_numbers: Vec<String>,
    /// When the court received the petition with the number of the package.
    pub court_filed_at: Option<Timestamp>,
}

/// Only for a person who can already see the package: the numbers are as confidential as its own.
pub(super) async fn load_attempts(package: &FilingPackage) -> laravel::Result<PackageAttempts> {
    let rows = FilingAttempt::query()
        .filter(FilingAttempt::firm_id.eq(package.firm_id) & FilingAttempt::filing_package_id.eq(package.id))
        .order_by(FilingAttempt::created_at.desc())
        .order_by(FilingAttempt::id.desc())
        .get()
        .await?;
    let names = load_user_names(rows.iter().filter_map(|r| r.actor_user_id)).await?;
    let other_court_numbers = other_court_numbers(package, &rows);
    let court_filed_at = package
        .protocol_number_text()
        .and_then(|number| court_time_of(package, &rows, &number));
    let views = rows
        .into_iter()
        .map(|row| AttemptView {
            id: row.id,
            court_numbers: row.court_numbers(),
            filer_channel: row.filer_channel,
            actor_name: row.actor_user_id.and_then(|id| names.get(&id).cloned()),
            actor_user_id: row.actor_user_id,
            status: row.status,
            error_code: row.error_code,
            receipt_sha256: row.receipt_sha256,
            court_filed_at: row.court_filed_at,
            created_at: row.created_at,
        })
        .collect();
    Ok(PackageAttempts {
        views,
        other_court_numbers,
        court_filed_at,
    })
}

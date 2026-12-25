//! The row that says how one attempt ended and which numbers the court gave (#212, #457).

use laravel::crypt;
use laravel::db::Transaction;

use crate::models::{FilingAttempt, FilingPackage};
use crate::services::court_filing::workflow_helpers::normalized_protocol_key;

/// The numbers are encrypted here, so a caller cannot store one as plain text.
#[derive(Default)]
pub(super) struct NewAttempt<'a> {
    pub channel: &'a str,
    pub actor_user_id: i64,
    pub status: &'a str,
    pub error_code: Option<&'a str>,
    pub receipt_sha256: Option<&'a str>,
    pub protocol_plain: Option<&'a str>,
    pub secondary_protocol_plain: Option<&'a str>,
    pub recovery_key: Option<&'a str>,
}

pub(super) async fn insert_attempt_tx(
    tx: &mut Transaction<'_>,
    package: &FilingPackage,
    new: NewAttempt<'_>,
) -> laravel::Result<FilingAttempt> {
    tx.query(
        "INSERT INTO filing_attempts (
            firm_id, filing_package_id, filer_channel, actor_user_id, status, error_code, receipt_sha256,
            protocol_number_encrypted, secondary_protocol_encrypted, recovery_key, created_at
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,NOW())
        RETURNING *",
    )
    .bind(package.firm_id)
    .bind(package.id)
    .bind(new.channel)
    .bind(new.actor_user_id)
    .bind(new.status)
    .bind(new.error_code)
    .bind(new.receipt_sha256)
    .bind(encrypt_number(new.protocol_plain)?)
    .bind(encrypt_number(new.secondary_protocol_plain)?)
    .bind(new.recovery_key)
    .select_as::<FilingAttempt>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(500))
}

fn encrypt_number(plain: Option<&str>) -> laravel::Result<Option<String>> {
    plain
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(crypt::encrypt_string)
        .transpose()
}

/// Numbers that a court gave in some attempt and that the package itself does not show, oldest first. The lawyer
/// must see each of them: it may be a second filing of the same petition.
pub fn other_court_numbers(package: &FilingPackage, attempts: &[FilingAttempt]) -> Vec<String> {
    let mut seen: Vec<String> = [package.protocol_number_text(), package.secondary_protocol_text()]
        .into_iter()
        .flatten()
        .map(|n| normalized_protocol_key(&n))
        .collect();
    let mut ordered: Vec<&FilingAttempt> = attempts.iter().collect();
    ordered.sort_by_key(|a| a.id);
    let mut others = Vec::new();
    for number in ordered.into_iter().flat_map(FilingAttempt::court_numbers) {
        let key = normalized_protocol_key(&number);
        if !seen.contains(&key) {
            seen.push(key);
            others.push(number);
        }
    }
    others
}

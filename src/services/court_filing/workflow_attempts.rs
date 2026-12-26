//! The row that says how one attempt ended and which numbers the court gave (#212, #457).

use laravel::crypt;
use laravel::db::Transaction;
use laravel::time::Timestamp;

use crate::models::{FilingAttempt, FilingPackage};
use crate::services::court_filing::workflow_helpers::normalized_protocol_key;
use crate::services::court_filing::workflow_protocol::validate_filed_at;
use crate::support::lenient_encrypted::Unreadable;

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
    pub court_filed_at: Option<Timestamp>,
}

pub(super) async fn insert_attempt_tx(
    tx: &mut Transaction<'_>,
    package: &FilingPackage,
    new: NewAttempt<'_>,
) -> laravel::Result<FilingAttempt> {
    tx.query(
        "INSERT INTO filing_attempts (
            firm_id, filing_package_id, filer_channel, actor_user_id, status, error_code, receipt_sha256,
            protocol_number_encrypted, secondary_protocol_encrypted, recovery_key, court_filed_at, created_at
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,NOW())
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
    .bind(new.court_filed_at)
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

/// When the court received the petition that has this number, as the court itself said. The package keeps the time of a
/// number that was saved before its attempt ended; every other answer has it on the attempt. A court whose clock is ahead
/// gives a time in the future: no filing can be registered with it, so it is not offered until it has passed.
pub fn court_time_of(package: &FilingPackage, attempts: &[FilingAttempt], number: &str) -> Option<Timestamp> {
    said_by_court(package, attempts, number).filter(|time| validate_filed_at(*time).is_ok())
}

fn said_by_court(package: &FilingPackage, attempts: &[FilingAttempt], number: &str) -> Option<Timestamp> {
    let wanted = normalized_protocol_key(number);
    let is_wanted = |answered: Result<Option<&String>, Unreadable>| matches!(answered, Ok(Some(number)) if normalized_protocol_key(number) == wanted);
    if is_wanted(package.saved_protocol())
        && let Some(saved) = package.court_filed_at
    {
        return Some(saved);
    }
    attempts
        .iter()
        .filter(|a| is_wanted(a.protocol_number_encrypted.read("filing_attempts", a.id)))
        .filter_map(|a| a.court_filed_at.map(|time| (a.id, time)))
        .max_by_key(|(id, _)| *id)
        .map(|(_, time)| time)
}

/// The same, for a filing registered by hand without a date.
pub async fn court_time_for(package: &FilingPackage, number: &str) -> laravel::Result<Option<Timestamp>> {
    let attempts = FilingAttempt::query()
        .filter(FilingAttempt::firm_id.eq(package.firm_id) & FilingAttempt::filing_package_id.eq(package.id))
        .get()
        .await?;
    Ok(court_time_of(package, &attempts, number))
}

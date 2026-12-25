//! Protocol validation and immediate pre-storage persistence (#436, #457).

use laravel::crypt;
use laravel::db::{self, Transaction};
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::filing_package::STATUS_SUBMITTING;
use crate::services::court_filing::mni_reply::is_plausible_protocol;
use crate::services::court_filing::workflow_helpers::{
    conflicting_protocol_sha256, insert_activity_tx, lock_package, replaced_unconfirmed_protocol_sha256,
};

const PERSIST_CLAIMED_PROTOCOL_SQL: &str = "UPDATE filing_packages
    SET protocol_number_encrypted = CASE
            WHEN protocol_unconfirmed THEN $1
            ELSE COALESCE(protocol_number_encrypted, $1)
        END,
        secondary_protocol_encrypted = CASE
            WHEN protocol_unconfirmed THEN NULL
            WHEN $4 THEN $1
            ELSE secondary_protocol_encrypted
        END,
        protocol_unconfirmed = FALSE,
        court_filed_at = CASE WHEN $4 THEN court_filed_at ELSE $5 END,
        revision = revision + 1,
        updated_at = NOW()
    WHERE firm_id = $2 AND id = $3";

/// A number the court gave with a clear "success", and when it says it received the petition.
#[derive(Clone, Copy)]
pub(super) struct ConfirmedNumber<'a> {
    pub plain: &'a str,
    pub encrypted: &'a str,
    pub court_filed_at: Timestamp,
}

/// The text is not a number that a court gives. Every other code of `validate_and_encrypt_protocol` is a failure of ours.
pub(super) const INVALID_PROTOCOL_CODE: &str = "missing_protocol_number";

pub(super) enum ProtocolSaveState {
    Saved(i64),
    ClaimLost,
}

pub(super) fn validate_filed_at(filed_at: Timestamp) -> laravel::Result<()> {
    if filed_at > laravel::now().timestamp() + 1.minute() {
        return Err(invalid(
            "filed_at",
            "A data e hora do protocolo não podem estar no futuro.",
        ));
    }
    Ok(())
}

pub(super) fn validate_and_encrypt_protocol(raw: &str) -> Result<(&str, String), (&'static str, laravel::Error)> {
    let trimmed = raw.trim();
    if !is_plausible_protocol(trimmed) {
        let err = invalid(
            "protocol_number",
            "Informe um número de protocolo válido com ao menos um dígito diferente de zero (até 120 caracteres).",
        );
        return Err((INVALID_PROTOCOL_CODE, err));
    }
    let enc = crypt::encrypt_string(trimmed).map_err(|err| ("protocol_encrypt_failed", err))?;
    Ok((trimmed, enc))
}

/// Text that is no number is recorded without one. A number that could not be encrypted is an error:
/// an answer recorded without it would lose it.
pub(super) fn number_to_record<'a>(
    checked: Result<(&'a str, String), (&'static str, laravel::Error)>,
) -> laravel::Result<Option<(&'a str, String)>> {
    match checked {
        Ok(number) => Ok(Some(number)),
        Err((INVALID_PROTOCOL_CODE, _)) => Ok(None),
        Err((_, err)) => Err(err),
    }
}

/// Persists `protocol_number_encrypted` on the claimed `submitting` row in its own transaction
/// BEFORE any receipt storage runs (never overwriting an already-saved confirmed protocol).
pub(super) async fn persist_claimed_protocol(
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    claimed_revision: i64,
    number: ConfirmedNumber<'_>,
) -> laravel::Result<ProtocolSaveState> {
    db::transaction(async |tx| {
        persist_claimed_protocol_tx(tx, firm_id, package_id, actor_id, claimed_revision, number).await
    })
    .await
}

async fn persist_claimed_protocol_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    claimed_revision: i64,
    number: ConfirmedNumber<'_>,
) -> laravel::Result<ProtocolSaveState> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    if locked.status != STATUS_SUBMITTING || locked.revision != claimed_revision {
        return Ok(ProtocolSaveState::ClaimLost);
    }
    let replaced_unconfirmed_sha = replaced_unconfirmed_protocol_sha256(&locked, number.plain);
    let conflict_sha = if locked.protocol_unconfirmed {
        None
    } else {
        conflicting_protocol_sha256(locked.protocol_number_encrypted.as_deref(), number.plain)
    };
    tx.query(PERSIST_CLAIMED_PROTOCOL_SQL)
        .bind(number.encrypted)
        .bind(firm_id)
        .bind(package_id)
        .bind(conflict_sha.is_some())
        .bind(number.court_filed_at)
        .update()
        .await?;
    log_conflicting_protocol_tx(
        tx,
        firm_id,
        actor_id,
        package_id,
        conflict_sha,
        replaced_unconfirmed_sha,
    )
    .await?;
    Ok(ProtocolSaveState::Saved(claimed_revision + 1))
}

async fn log_conflicting_protocol_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_id: i64,
    package_id: i64,
    conflict_sha: Option<String>,
    replaced_unconfirmed_sha: Option<String>,
) -> laravel::Result<()> {
    if let Some(sha) = conflict_sha {
        insert_activity_tx(
            tx,
            firm_id,
            actor_id,
            "filing_package.conflicting_protocol_received",
            "filing_package",
            package_id,
            json!({ "second_protocol_sha256": sha }),
        )
        .await?;
    }
    if let Some(sha) = replaced_unconfirmed_sha {
        insert_activity_tx(
            tx,
            firm_id,
            actor_id,
            "filing_package.unconfirmed_protocol_replaced",
            "filing_package",
            package_id,
            json!({ "replaced_unconfirmed_protocol_sha256": sha }),
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_that_could_not_be_encrypted_is_an_error_and_not_a_missing_number() {
        let broken = number_to_record(Err(("protocol_encrypt_failed", laravel::abort(500))));
        assert!(broken.is_err(), "the number must not get lost");
        let no_number = number_to_record(Err((INVALID_PROTOCOL_CODE, laravel::abort(422))));
        assert!(no_number.expect("recorded without a number").is_none());
    }
}

//! Recovery of stale `submitting` packages, late-reply recording, and court-check clearance (#436).

use std::time::Duration;

use laravel::db::{self, Transaction};
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::filing_package::{
    ATTEMPT_STATUS_HANDOFF_REQUIRED, ATTEMPT_STATUS_SUBMITTED, STATUS_FILED, STATUS_HANDOFF_REQUIRED, STATUS_SUBMITTING,
};
use crate::models::{FilingAttempt, FilingPackage, LegalCase, User, record_activity};
use crate::services::court_filing::FilingSubmissionResult;
use crate::services::court_filing::workflow_helpers::{
    check_revision, conflicting_protocol_sha256, insert_activity_tx, lock_package, log_package_event, protocol_sha256,
    reject_submitting,
};
use crate::services::court_filing::workflow_receipt::insert_attempt_returning;
use crate::services::court_filing::workflow_storage::ReceiptStorage;
use crate::services::court_filing::workflow_submit::SubmitOutcome;

/// Packages stuck in `submitting` longer than this threshold are moved to `handoff_required`.
pub const STALE_SUBMITTING_MINUTES: i64 = 5;

const SYSTEM_RECOVERY_CHANNEL: &str = "system";
const STALLED_ERROR_CODE: &str = "submitting_stalled_timeout";
const LATE_REPLY_ERROR_CODE: &str = "late_reply_after_sweep";
const LATE_REPLY_ALREADY_FILED_CODE: &str = "late_reply_on_filed_package";
const LATE_REPLY_ALREADY_FILED_CONFIRMED_CODE: &str = "late_reply_confirmed_filed_protocol";

#[derive(Clone, Debug, Serialize)]
pub struct UnresolvedCaseHandoff {
    pub package_id: i64,
    pub status: String,
    pub protocol_number: Option<String>,
}

/// Finds any other package on the same case (including a `cancelled` or `submitting` one)
/// that blocks confirming or sending a new package until resolved.
pub async fn find_unresolved_case_handoff(
    firm_id: i64,
    legal_case_id: i64,
    exclude_package_id: i64,
) -> laravel::Result<Option<UnresolvedCaseHandoff>> {
    let blocking_state = (FilingPackage::handoff_requires_court_check.eq(true)
        & FilingPackage::status.ne(STATUS_FILED))
        | FilingPackage::status.eq(STATUS_SUBMITTING);
    let row = FilingPackage::query()
        .filter(
            FilingPackage::firm_id.eq(firm_id)
                & FilingPackage::legal_case_id.eq(legal_case_id)
                & FilingPackage::id.ne(exclude_package_id)
                & blocking_state,
        )
        .order_by(FilingPackage::updated_at.desc())
        .order_by(FilingPackage::id.desc())
        .first()
        .await?;
    Ok(row.map(|p| UnresolvedCaseHandoff {
        package_id: p.id,
        protocol_number: p.protocol_number_text(),
        status: p.status,
    }))
}

/// Records that a human lawyer checked the court portal after an unclear attempt and found no filing.
/// Refuses when the court already returned a protocol number (in that case, upload the receipt).
/// Allowed on `cancelled` flagged packages so the lawyer can unblock new packages for the same case.
pub async fn record_handoff_court_check(
    package: &FilingPackage,
    actor: &User,
    expected_revision: i64,
    confirmed_absent: bool,
) -> laravel::Result<FilingPackage> {
    if !confirmed_absent {
        return Err(invalid(
            "confirmed_absent",
            "Confirme que você conferiu no portal do tribunal e que o protocolo não consta nos autos.",
        ));
    }
    db::transaction(async |tx| {
        record_court_check_tx(tx, package.firm_id, package.id, actor.id, expected_revision).await
    })
    .await?;
    log_package_event(
        package.firm_id,
        actor.id,
        "filing_package.court_check_recorded",
        package.id,
        json!({ "checked_by_user_id": actor.id }),
    )
    .await?;
    FilingPackage::find_or_fail(package.id).await
}

async fn record_court_check_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    expected_revision: i64,
) -> laravel::Result<()> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    ensure_court_check_allowed(&locked, expected_revision)?;
    tx.query(
        "UPDATE filing_packages
         SET handoff_requires_court_check = FALSE,
             court_checked_by_user_id = $1,
             court_checked_at = NOW(),
             revision = revision + 1,
             updated_at = NOW()
         WHERE firm_id = $2 AND id = $3",
    )
    .bind(actor_id)
    .bind(locked.firm_id)
    .bind(locked.id)
    .update()
    .await?;
    Ok(())
}

fn ensure_court_check_allowed(locked: &FilingPackage, expected_revision: i64) -> laravel::Result<()> {
    if locked.status == STATUS_FILED {
        return Err(invalid("status", "Este pacote já foi protocolado."));
    }
    reject_submitting(locked)?;
    check_revision(locked, expected_revision)?;
    if !locked.handoff_requires_court_check {
        return Err(invalid(
            "handoff",
            "Este pacote não possui conferência pendente após envio inconclusivo.",
        ));
    }
    if locked.protocol_number_encrypted.is_some() {
        return Err(invalid(
            "handoff",
            "O tribunal já retornou um número de protocolo para este pacote. Não é possível declarar ausência de protocolo; confira no tribunal e registre o comprovante manualmente.",
        ));
    }
    Ok(())
}

/// Moves every `filing_packages` row stuck in `submitting` with `updated_at <= cutoff` to
/// `handoff_required`, locking rows with `FOR UPDATE SKIP LOCKED` so concurrent sweeps are safe.
pub async fn recover_stale_submitting_packages(cutoff: Timestamp) -> laravel::Result<u64> {
    let recovered = db::transaction(async |tx| recover_stale_tx(tx, cutoff).await).await?;
    for (firm_id, package_id, attempt_id) in &recovered {
        let _ = record_activity(
            Some(*firm_id),
            None,
            "filing_package.stalled_submitting_recovered",
            Some("filing_package"),
            Some(*package_id),
            json!({ "attempt_id": attempt_id, "error_code": STALLED_ERROR_CODE }),
        )
        .await;
    }
    Ok(recovered.len() as u64)
}

async fn recover_stale_tx(tx: &mut Transaction<'_>, cutoff: Timestamp) -> laravel::Result<Vec<(i64, i64, i64)>> {
    let rows: Vec<(i64, i64)> = tx
        .query(
            "SELECT firm_id, id
             FROM filing_packages
             WHERE status = $1 AND updated_at <= $2
             ORDER BY updated_at ASC
             LIMIT 100
             FOR UPDATE SKIP LOCKED",
        )
        .bind(STATUS_SUBMITTING)
        .bind(cutoff)
        .select_as::<(i64, i64)>()
        .await?;

    let mut out = Vec::with_capacity(rows.len());
    for (firm_id, package_id) in rows {
        let attempt_id = mark_stalled_handoff_tx(tx, firm_id, package_id).await?;
        out.push((firm_id, package_id, attempt_id));
    }
    Ok(out)
}

async fn mark_stalled_handoff_tx(tx: &mut Transaction<'_>, firm_id: i64, package_id: i64) -> laravel::Result<i64> {
    let attempt_id = tx
        .query(
            "INSERT INTO filing_attempts (
                firm_id, filing_package_id, filer_channel, actor_user_id, status, error_code, receipt_sha256, created_at
            ) VALUES ($1,$2,$3,NULL,$4,$5,NULL,NOW())
            RETURNING id",
        )
        .bind(firm_id)
        .bind(package_id)
        .bind(SYSTEM_RECOVERY_CHANNEL)
        .bind(ATTEMPT_STATUS_HANDOFF_REQUIRED)
        .bind(STALLED_ERROR_CODE)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;

    tx.query(
        "UPDATE filing_packages
         SET status = $1,
             handoff_requires_court_check = TRUE,
             court_checked_by_user_id = NULL,
             court_checked_at = NULL,
             revision = revision + 1,
             updated_at = NOW()
         WHERE firm_id = $2 AND id = $3",
    )
    .bind(STATUS_HANDOFF_REQUIRED)
    .bind(firm_id)
    .bind(package_id)
    .update()
    .await?;
    Ok(attempt_id)
}

pub(super) struct LateReplyInput<'a> {
    pub channel: &'static str,
    pub protocol_plain: &'a str,
    pub protocol_encrypted: &'a str,
    pub receipt_sha256: &'a str,
    pub result: Option<&'a FilingSubmissionResult>,
    pub storage_timeout: Duration,
}

enum LateReplyTxResult {
    AlreadyFiled {
        package: FilingPackage,
        attempt: FilingAttempt,
        error_code: &'static str,
        matches_existing: bool,
    },
    Recorded {
        package: FilingPackage,
        attempt: FilingAttempt,
        persisted_protocol_plain: String,
    },
}

/// Persists a late court reply in two strict phases:
/// 1. First transaction immediately saves `protocol_number_encrypted` (never overwriting an existing
///    protocol), sets `handoff_requires_court_check = TRUE`, and records the attempt + audit entry.
///    If the row is already `filed`, logs the conflict and returns `AlreadyFiledLateReply` without
///    storing any file or touching the package.
/// 2. Only for unfiled rows, archives the court receipt in Vault only (NEVER creating a deadline
///    `filing_proof`), then attaches the Vault document ID in a short second transaction if the row
///    is still unfiled and holds the same protocol.
pub(super) async fn record_late_reply(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    input: LateReplyInput<'_>,
    storage: &dyn ReceiptStorage,
) -> laravel::Result<SubmitOutcome> {
    let tx1 = db::transaction(async |tx| record_late_reply_tx(tx, package.firm_id, package.id, actor.id, &input).await)
        .await?;
    match tx1 {
        LateReplyTxResult::AlreadyFiled {
            package,
            attempt,
            error_code,
            matches_existing,
        } => Ok(SubmitOutcome::AlreadyFiledLateReply {
            package,
            attempt,
            error_code: error_code.to_string(),
            matches_existing,
        }),
        LateReplyTxResult::Recorded {
            package: saved_pkg,
            attempt,
            persisted_protocol_plain,
        } => {
            let final_pkg =
                store_and_attach_late_receipt(saved_pkg, legal_case, actor, &input, &persisted_protocol_plain, storage)
                    .await;
            Ok(SubmitOutcome::HandoffRequired {
                package: final_pkg,
                attempt,
                error_code: LATE_REPLY_ERROR_CODE.to_string(),
            })
        }
    }
}

async fn store_and_attach_late_receipt(
    saved_pkg: FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    input: &LateReplyInput<'_>,
    expected_proto: &str,
    storage: &dyn ReceiptStorage,
) -> FilingPackage {
    let Some(result) = input.result else {
        return saved_pkg;
    };
    let Ok(doc_id) = storage
        .store_late_reply_vault_receipt(legal_case, actor, result, input.storage_timeout)
        .await
    else {
        return saved_pkg;
    };
    attach_late_reply_vault_doc(saved_pkg.firm_id, saved_pkg.id, doc_id, expected_proto)
        .await
        .unwrap_or(saved_pkg)
}

async fn record_late_reply_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    input: &LateReplyInput<'_>,
) -> laravel::Result<LateReplyTxResult> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    if locked.status == STATUS_FILED {
        return record_late_reply_on_filed_tx(tx, locked, actor_id, input).await;
    }
    let conflict_sha = conflicting_protocol_sha256(locked.protocol_number_encrypted.as_deref(), input.protocol_plain);
    let attempt = insert_attempt_returning(
        tx,
        locked.firm_id,
        locked.id,
        input.channel,
        actor_id,
        ATTEMPT_STATUS_HANDOFF_REQUIRED,
        Some(LATE_REPLY_ERROR_CODE),
        Some(input.receipt_sha256),
    )
    .await?;
    let updated = update_package_late_reply_tx(tx, &locked, input.protocol_encrypted).await?;
    log_late_reply_recorded_tx(tx, &locked, actor_id, attempt.id, input, conflict_sha).await?;
    let persisted = updated
        .protocol_number_text()
        .unwrap_or_else(|| input.protocol_plain.to_string());
    Ok(LateReplyTxResult::Recorded {
        package: updated,
        attempt,
        persisted_protocol_plain: persisted,
    })
}

async fn log_late_reply_recorded_tx(
    tx: &mut Transaction<'_>,
    locked: &FilingPackage,
    actor_id: i64,
    attempt_id: i64,
    input: &LateReplyInput<'_>,
    second_protocol_sha256: Option<String>,
) -> laravel::Result<()> {
    insert_activity_tx(
        tx,
        locked.firm_id,
        actor_id,
        "filing_package.late_reply_recorded",
        "filing_package",
        locked.id,
        json!({
            "attempt_id": attempt_id,
            "channel": input.channel,
            "error_code": LATE_REPLY_ERROR_CODE,
            "receipt_sha256": input.receipt_sha256,
            "second_protocol_sha256": second_protocol_sha256,
        }),
    )
    .await
}

async fn record_late_reply_on_filed_tx(
    tx: &mut Transaction<'_>,
    locked: FilingPackage,
    actor_id: i64,
    input: &LateReplyInput<'_>,
) -> laravel::Result<LateReplyTxResult> {
    let conflict_sha = conflicting_protocol_sha256(locked.protocol_number_encrypted.as_deref(), input.protocol_plain);
    let matches_existing = conflict_sha.is_none();
    let (attempt_status, error_code) = if matches_existing {
        (ATTEMPT_STATUS_SUBMITTED, LATE_REPLY_ALREADY_FILED_CONFIRMED_CODE)
    } else {
        (ATTEMPT_STATUS_HANDOFF_REQUIRED, LATE_REPLY_ALREADY_FILED_CODE)
    };
    let attempt = insert_attempt_returning(
        tx,
        locked.firm_id,
        locked.id,
        input.channel,
        actor_id,
        attempt_status,
        Some(error_code),
        Some(input.receipt_sha256),
    )
    .await?;
    log_already_filed_late_reply_tx(tx, &locked, actor_id, attempt.id, input, error_code, conflict_sha).await?;
    Ok(LateReplyTxResult::AlreadyFiled {
        package: locked,
        attempt,
        error_code,
        matches_existing,
    })
}

async fn log_already_filed_late_reply_tx(
    tx: &mut Transaction<'_>,
    locked: &FilingPackage,
    actor_id: i64,
    attempt_id: i64,
    input: &LateReplyInput<'_>,
    error_code: &str,
    second_protocol_sha256: Option<String>,
) -> laravel::Result<()> {
    let meta = json!({
        "attempt_id": attempt_id,
        "channel": input.channel,
        "error_code": error_code,
        "matches_existing_protocol": second_protocol_sha256.is_none(),
        "receipt_sha256": input.receipt_sha256,
        "protocol_sha256": protocol_sha256(input.protocol_plain),
        "second_protocol_sha256": second_protocol_sha256,
    });
    insert_activity_tx(
        tx,
        locked.firm_id,
        actor_id,
        "filing_package.late_reply_on_filed_package",
        "filing_package",
        locked.id,
        meta,
    )
    .await
}

async fn update_package_late_reply_tx(
    tx: &mut Transaction<'_>,
    locked: &FilingPackage,
    protocol_encrypted: &str,
) -> laravel::Result<FilingPackage> {
    tx.query(
        "UPDATE filing_packages
         SET status = $1,
             handoff_requires_court_check = TRUE,
             court_checked_by_user_id = NULL,
             court_checked_at = NULL,
             protocol_number_encrypted = COALESCE(protocol_number_encrypted, $2),
             revision = revision + 1,
             updated_at = NOW()
         WHERE firm_id = $3 AND id = $4
         RETURNING *",
    )
    .bind(STATUS_HANDOFF_REQUIRED)
    .bind(protocol_encrypted)
    .bind(locked.firm_id)
    .bind(locked.id)
    .select_as::<FilingPackage>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(500))
}

async fn attach_late_reply_vault_doc(
    firm_id: i64,
    package_id: i64,
    vault_doc_id: i64,
    expected_protocol_plain: &str,
) -> laravel::Result<FilingPackage> {
    db::transaction(async |tx| {
        let locked = lock_package(tx, firm_id, package_id).await?;
        if locked.status == STATUS_FILED || locked.protocol_number_text().as_deref() != Some(expected_protocol_plain) {
            return Ok(locked);
        }
        tx.query(
            "UPDATE filing_packages
             SET receipt_vault_document_id = COALESCE(receipt_vault_document_id, $1),
                 updated_at = NOW()
             WHERE firm_id = $2 AND id = $3
             RETURNING *",
        )
        .bind(vault_doc_id)
        .bind(firm_id)
        .bind(package_id)
        .select_as::<FilingPackage>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(500))
    })
    .await
}

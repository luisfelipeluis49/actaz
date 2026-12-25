//! What the court answered when the database refuses to record it (#457, ADR 0079).
//!
//! The answer goes two ways at once: back to the lawyer's page, and, when it has a number, into one encrypted
//! file on the Vault's disk. The page may already be closed; the file is recorded by the every-minute sweep as
//! soon as the database answers again, and then deleted. The server log never gets the number.

use std::time::Duration;

use laravel::db::{self, Transaction};
use laravel::stream::TryStreamExt;
use laravel::time::Timestamp;
use laravel::{crypt, storage};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::config::filesystems::VAULT_DISK;
use crate::models::{FilingPackage, User, record_activity};
use crate::services::court_filing::pje_browser::PJE_BROWSER_CHANNEL;
use crate::services::court_filing::pje_mni::PJE_MNI_CHANNEL;
use crate::services::court_filing::workflow_errors::{ErrorAttemptCtx, record_error_attempt_tx};
use crate::services::court_filing::workflow_helpers::protocol_sha256;
use crate::services::court_filing::workflow_outcome::SubmitOutcome;
use crate::services::court_filing::workflow_protocol::{number_to_record, validate_and_encrypt_protocol};
use crate::services::court_filing::workflow_recovery::{LateReplyInput, record_late_reply_tx};
use crate::services::court_filing::{CourtFilerError, FilingSubmissionResult};

/// Outside `firms/`, so `vault:sweep-orphans` never takes a waiting answer for an orphan.
pub const UNSAVED_ANSWERS_DIR: &str = "court-filing/unsaved-answers";
const MAX_ANSWERS_PER_SWEEP: usize = 100;
const RECORDED_LATE_CODE: &str = "answer_recorded_late";

/// The answer of one attempt, as far as the lawyer needs it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnsavedAnswer {
    /// False only when the request certainly never left.
    pub may_have_been_sent: bool,
    /// The court said "success". Otherwise its answer was unclear, or there was none.
    pub accepted: bool,
    pub error_code: Option<String>,
    pub protocol_number: Option<String>,
    pub protocol_unconfirmed: bool,
    pub secondary_protocol: Option<String>,
    pub court_message: Option<String>,
    pub receipt_sha256: Option<String>,
    /// The court's date and time for the number. It decides whether the filing was in time.
    pub filed_at: Option<Timestamp>,
    /// The number waits on the storage disk, so the sweep will record it. Otherwise only this answer has it.
    pub kept_on_disk: bool,
}

impl UnsavedAnswer {
    pub(super) fn from_answer(answer: &Result<FilingSubmissionResult, CourtFilerError>) -> Self {
        match answer {
            Ok(result) => Self {
                may_have_been_sent: true,
                accepted: true,
                protocol_number: Some(result.protocol_number.clone()),
                receipt_sha256: Some(hex::encode(Sha256::digest(&result.receipt_bytes))),
                filed_at: Some(result.filed_at),
                ..Self::default()
            },
            Err(err) => Self {
                may_have_been_sent: err.handoff_required,
                error_code: Some(err.code.to_string()),
                protocol_number: err.protocol_number.clone(),
                protocol_unconfirmed: err.protocol_unconfirmed,
                secondary_protocol: err.secondary_protocol.clone(),
                court_message: err.court_message.clone(),
                filed_at: err.filed_at,
                ..Self::default()
            },
        }
    }

    fn has_number(&self) -> bool {
        self.protocol_number.is_some() || self.secondary_protocol.is_some()
    }
}

#[derive(Serialize, Deserialize)]
struct WaitingAnswer {
    recovery_key: String,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    channel: String,
    accepted: bool,
    protocol_number: Option<String>,
    protocol_unconfirmed: bool,
    secondary_protocol: Option<String>,
    receipt_sha256: Option<String>,
    filed_at: Option<Timestamp>,
}

pub(super) async fn return_unsaved_answer(
    package: &FilingPackage,
    actor: &User,
    channel: &'static str,
    mut answer: UnsavedAnswer,
    storage_timeout: Duration,
) -> SubmitOutcome {
    answer.kept_on_disk = answer.has_number() && keep_on_disk(package, actor, channel, &answer, storage_timeout).await;
    tracing::error!(
        package_id = package.id,
        has_number = answer.has_number(),
        kept_on_disk = answer.kept_on_disk,
        "the database refused the answer of a court filing attempt"
    );
    SubmitOutcome::AnswerNotSaved(answer)
}

async fn keep_on_disk(
    package: &FilingPackage,
    actor: &User,
    channel: &'static str,
    answer: &UnsavedAnswer,
    limit: Duration,
) -> bool {
    let waiting = WaitingAnswer {
        recovery_key: uuid::Uuid::new_v4().to_string(),
        firm_id: package.firm_id,
        package_id: package.id,
        actor_id: actor.id,
        channel: channel.to_string(),
        accepted: answer.accepted,
        protocol_number: answer.protocol_number.clone(),
        protocol_unconfirmed: answer.protocol_unconfirmed,
        secondary_protocol: answer.secondary_protocol.clone(),
        receipt_sha256: answer.receipt_sha256.clone(),
        filed_at: answer.filed_at,
    };
    matches!(tokio::time::timeout(limit, write_waiting(&waiting)).await, Ok(Ok(())))
}

async fn write_waiting(waiting: &WaitingAnswer) -> laravel::Result<()> {
    let sealed = crypt::encrypt_string(&serde_json::to_string(waiting)?)?;
    let path = format!("{UNSAVED_ANSWERS_DIR}/{}.enc", waiting.recovery_key);
    storage::disk(VAULT_DISK)?.put(&path, sealed).await
}

/// Records every waiting answer and deletes its file. One that still cannot be recorded waits for the next run.
pub async fn recover_unsaved_answers() -> laravel::Result<u64> {
    let mut paths = storage::disk(VAULT_DISK)?.files(UNSAVED_ANSWERS_DIR);
    let mut recovered = 0;
    let mut seen = 0;
    while let Some(path) = paths.try_next().await? {
        if seen == MAX_ANSWERS_PER_SWEEP {
            break;
        }
        seen += 1;
        match recover_one(&path).await {
            Ok(()) => recovered += 1,
            Err(_) => tracing::error!(path, "a waiting court answer could not be recorded yet"),
        }
    }
    Ok(recovered)
}

async fn recover_one(path: &str) -> laravel::Result<()> {
    let disk = storage::disk(VAULT_DISK)?;
    let sealed = String::from_utf8(disk.get(path).await?.to_vec())?;
    let waiting: WaitingAnswer = serde_json::from_str(&crypt::decrypt_string(&sealed)?)?;
    let package = FilingPackage::query()
        .filter(FilingPackage::firm_id.eq(waiting.firm_id) & FilingPackage::id.eq(waiting.package_id))
        .first()
        .await?;
    if package.is_some() {
        db::transaction(async |tx| record_waiting_tx(tx, &waiting).await).await?;
    } else {
        log_answer_without_package(&waiting).await?;
    }
    disk.delete(path).await
}

async fn record_waiting_tx(tx: &mut Transaction<'_>, waiting: &WaitingAnswer) -> laravel::Result<()> {
    let already = tx
        .query("SELECT EXISTS (SELECT 1 FROM filing_attempts WHERE firm_id = $1 AND recovery_key = $2)")
        .bind(waiting.firm_id)
        .bind(&waiting.recovery_key)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if already {
        return Ok(());
    }
    let checked = waiting.protocol_number.as_deref().map(validate_and_encrypt_protocol);
    let number = checked.map_or(Ok(None), number_to_record)?;
    match number {
        Some((plain, encrypted)) if waiting.accepted => {
            let input = LateReplyInput {
                channel: channel_name(&waiting.channel),
                protocol_plain: plain,
                protocol_encrypted: &encrypted,
                receipt_sha256: waiting.receipt_sha256.as_deref().unwrap_or_default(),
                result: None,
                storage_timeout: Duration::ZERO,
                recovery_key: Some(&waiting.recovery_key),
                court_filed_at: waiting.filed_at,
            };
            record_late_reply_tx(tx, waiting.firm_id, waiting.package_id, waiting.actor_id, &input).await?;
        }
        number => record_unclear_tx(tx, waiting, number.as_ref()).await?,
    }
    Ok(())
}

async fn record_unclear_tx(
    tx: &mut Transaction<'_>,
    waiting: &WaitingAnswer,
    number: Option<&(&str, String)>,
) -> laravel::Result<()> {
    let ctx = ErrorAttemptCtx {
        claimed_revision: 0,
        previous_status: "",
        channel: channel_name(&waiting.channel),
        protocol_plain: number.map(|(plain, _)| *plain),
        protocol_encrypted: number.map(|(_, encrypted)| encrypted.as_str()),
        protocol_unconfirmed: waiting.protocol_unconfirmed,
        secondary_protocol_plain: waiting.secondary_protocol.as_deref(),
        recovery_key: Some(&waiting.recovery_key),
        court_filed_at: waiting.filed_at,
    };
    let err = CourtFilerError::handoff(RECORDED_LATE_CODE);
    record_error_attempt_tx(tx, waiting.firm_id, waiting.package_id, waiting.actor_id, &ctx, &err).await?;
    Ok(())
}

fn channel_name(stored: &str) -> &'static str {
    match stored {
        PJE_BROWSER_CHANNEL => PJE_BROWSER_CHANNEL,
        "fake" => "fake",
        _ => PJE_MNI_CHANNEL,
    }
}

/// The case was erased while its answer waited, so only hashes of the numbers stay, for the audit. When that
/// fails, the file stays too.
async fn log_answer_without_package(waiting: &WaitingAnswer) -> laravel::Result<()> {
    record_activity(
        Some(waiting.firm_id),
        None,
        "filing_package.answer_without_package",
        Some("filing_package"),
        Some(waiting.package_id),
        json!({
            "protocol_sha256": waiting.protocol_number.as_deref().map(protocol_sha256),
            "secondary_protocol_sha256": waiting.secondary_protocol.as_deref().map(protocol_sha256),
        }),
    )
    .await?;
    Ok(())
}

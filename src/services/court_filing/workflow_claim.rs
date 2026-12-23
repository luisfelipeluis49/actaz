//! Atomic filing-package claim transaction and confirmation verification (#212, #436, #457, ADR 0079).

use laravel::crypt;
use laravel::db::{self, Transaction};
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::filing_package::{STATUS_CONFIRMED, STATUS_HANDOFF_REQUIRED, STATUS_SUBMITTING};
use crate::models::{FilingPackage, FilingPackageAttachment, LEVEL_SIGILOSO, User};
use crate::services::court_filing::checklist::{
    PreflightAttachmentInput, compute_confirmed_manifest_sha256, compute_manifest_sha256,
};
use crate::services::court_filing::mni_reply::is_plausible_protocol;
use crate::services::court_filing::workflow_guards::{
    LockedCaseState, enforce_automated_claim_guards_tx, load_confirmed_attachments_tx,
    lock_case_and_package_checking_blockers_tx, lock_case_state_tx,
};
use crate::services::court_filing::workflow_helpers::{
    check_revision, conflicting_protocol_sha256, insert_activity_tx, is_flagged_protocol_recovery, lock_package,
    normalized_protocol_key, parse_package_cnj_digits, reject_submitting, reject_terminal,
};
use crate::services::court_filing::{FilingAttachmentSpec, FilingRequest, ManualReceiptInput};

pub(super) struct ClaimedSubmission {
    pub request: FilingRequest,
    pub claimed_revision: i64,
    pub previous_status: String,
    pub channel: &'static str,
    pub manifest_drifted: bool,
}

pub(super) async fn prepare_filing_request(
    package: &FilingPackage,
    actor: &User,
    expected_revision: i64,
    channel: &'static str,
    credential_id: Option<i64>,
    manual_receipt: Option<ManualReceiptInput>,
) -> laravel::Result<ClaimedSubmission> {
    db::transaction(async |tx| {
        prepare_filing_request_tx(
            tx,
            package,
            actor,
            expected_revision,
            channel,
            credential_id,
            manual_receipt,
        )
        .await
    })
    .await
}

async fn prepare_filing_request_tx(
    tx: &mut Transaction<'_>,
    package: &FilingPackage,
    actor: &User,
    expected_revision: i64,
    channel: &'static str,
    credential_id: Option<i64>,
    mut manual_receipt: Option<ManualReceiptInput>,
) -> laravel::Result<ClaimedSubmission> {
    let is_manual = channel == "manual";
    let (case_state, locked, protocol_recovery) = lock_for_claim_tx(tx, package, expected_revision, is_manual).await?;
    if is_manual && let Some(ref mut receipt) = manual_receipt {
        reconcile_manual_protocol(&locked, receipt)?;
    }
    if !is_manual && channel != "fake" {
        enforce_automated_claim_guards_tx(tx, &case_state, &locked, actor.id, credential_id).await?;
    }
    let manifest = verify_and_load_manifest_tx(tx, &case_state, &locked, actor, is_manual, protocol_recovery).await?;
    let manifest_drifted = manifest.manifest_drifted;
    let previous_status = locked.status.clone();
    let claimed_revision = claim_submitting_tx(tx, locked.firm_id, locked.id, locked.revision).await?;
    let request = build_filing_request(locked, case_state, manifest, manual_receipt);
    Ok(ClaimedSubmission {
        request,
        claimed_revision,
        previous_status,
        channel,
        manifest_drifted,
    })
}

async fn lock_for_claim_tx(
    tx: &mut Transaction<'_>,
    package: &FilingPackage,
    expected_revision: i64,
    is_manual: bool,
) -> laravel::Result<(LockedCaseState, FilingPackage, bool)> {
    let (case_state, locked) = if is_manual {
        let cs = lock_case_state_tx(tx, package.firm_id, package.legal_case_id).await?;
        let pkg = lock_package(tx, package.firm_id, package.id).await?;
        (cs, pkg)
    } else {
        lock_case_and_package_checking_blockers_tx(tx, package.firm_id, package.legal_case_id, package.id).await?
    };
    let protocol_recovery = is_manual && is_flagged_protocol_recovery(&locked);
    if !protocol_recovery {
        reject_terminal(&locked)?;
    }
    reject_submitting(&locked)?;
    check_revision(&locked, expected_revision)?;
    Ok((case_state, locked, protocol_recovery))
}

pub(super) async fn load_attachment_rows(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
) -> laravel::Result<Vec<FilingPackageAttachment>> {
    tx.query(
        "SELECT * FROM filing_package_attachments
         WHERE firm_id = $1 AND filing_package_id = $2
         ORDER BY position ASC, id ASC",
    )
    .bind(firm_id)
    .bind(package_id)
    .select_as::<FilingPackageAttachment>()
    .await
}

/// Reconciles a manual receipt's protocol against any saved protocol on the package (#436, #457):
/// - Rejects placeholder values without a non-zero digit (e.g., `"0"`).
/// - When the saved protocol is UNCONFIRMED (from an unclear/fault reply), accepts whatever
///   verified number the lawyer typed from the court portal, even if it differs.
/// - When the saved protocol is CONFIRMED, refuses any different number (comparing letters and
///   digits only) and canonicalizes formatting differences to the saved value.
fn reconcile_manual_protocol(locked: &FilingPackage, receipt: &mut ManualReceiptInput) -> laravel::Result<()> {
    if !is_plausible_protocol(&receipt.protocol_number) {
        return Err(invalid(
            "protocol_number",
            "Informe um número de protocolo válido com ao menos um dígito diferente de zero (até 120 caracteres).",
        ));
    }
    if locked.protocol_unconfirmed {
        receipt.protocol_number = receipt.protocol_number.trim().to_string();
        return Ok(());
    }
    let Some(saved) = locked.protocol_number_text() else {
        return Ok(());
    };
    if normalized_protocol_key(&saved) != normalized_protocol_key(&receipt.protocol_number) {
        return Err(invalid(
            "protocol_number",
            &format!(
                "Este pacote já possui o protocolo {saved} retornado pelo tribunal. Confira nos autos antes de registrar o comprovante."
            ),
        ));
    }
    receipt.protocol_number = saved;
    Ok(())
}

struct VerifiedManifest {
    confirmed_by_user_id: i64,
    confirmation_sha256: String,
    cnj_digits: String,
    attachments: Vec<(FilingPackageAttachment, String)>,
    manifest_drifted: bool,
}

async fn verify_and_load_manifest_tx(
    tx: &mut Transaction<'_>,
    case_state: &LockedCaseState,
    locked: &FilingPackage,
    actor: &User,
    is_manual: bool,
    legacy_recovery: bool,
) -> laravel::Result<VerifiedManifest> {
    let cnj_digits = parse_package_cnj_digits(locked)?;
    let confirmed = load_confirmed_attachments_tx(tx, locked.firm_id, locked.id, is_manual || legacy_recovery).await?;
    let v2_manifest = compute_confirmed_manifest_sha256(
        &cnj_digits,
        &locked.court_code,
        &locked.petition_kind,
        case_state.effective_sealed(),
        &case_state.confidentiality_level,
        case_state.instance.as_deref(),
        &confirmed.inputs,
    );
    let v1_manifest = compute_v1_manifest(&cnj_digits, locked, &confirmed.paired);
    let (confirmed_by_user_id, confirmation_sha256, manifest_drifted) = resolve_confirmation_for_channel(
        locked,
        actor,
        is_manual,
        legacy_recovery,
        confirmed.had_missing_vault_doc,
        &v2_manifest,
        &v1_manifest,
    )?;
    Ok(VerifiedManifest {
        confirmed_by_user_id,
        confirmation_sha256,
        cnj_digits,
        attachments: confirmed.paired,
        manifest_drifted,
    })
}

fn compute_v1_manifest(
    cnj_digits: &str,
    locked: &FilingPackage,
    paired: &[(FilingPackageAttachment, String)],
) -> String {
    let inputs: Vec<PreflightAttachmentInput> = paired
        .iter()
        .map(|(a, _)| PreflightAttachmentInput {
            position: a.position,
            role: a.role.clone(),
            mime_type: a.mime_type.clone(),
            size_bytes: a.size_bytes,
            document_sha256: a.document_sha256.clone(),
        })
        .collect();
    compute_manifest_sha256(cnj_digits, &locked.court_code, &locked.petition_kind, &inputs)
}

fn resolve_confirmation_for_channel(
    locked: &FilingPackage,
    actor: &User,
    is_manual: bool,
    legacy_recovery: bool,
    had_missing_vault_doc: bool,
    v2_manifest: &str,
    v1_manifest: &str,
) -> laravel::Result<(i64, String, bool)> {
    if legacy_recovery {
        let sha = locked
            .confirmation_sha256
            .clone()
            .unwrap_or_else(|| v2_manifest.to_string());
        let drifted = had_missing_vault_doc || (sha != v2_manifest && sha != v1_manifest);
        return Ok((locked.confirmed_by_user_id.unwrap_or(actor.id), sha, drifted));
    }
    let (confirmed_by, sha) = verify_confirmation(locked, actor, is_manual)?;
    if is_manual {
        let drifted = had_missing_vault_doc || (sha != v2_manifest && sha != v1_manifest);
        return Ok((confirmed_by, sha, drifted));
    }
    if v2_manifest != sha {
        return Err(invalid(
            "confirmation",
            "O conteúdo, a instância ou o nível de sigilo do processo ou de um documento foi alterado após a confirmação. Execute nova conferência e confirme novamente.",
        ));
    }
    Ok((confirmed_by, sha, false))
}

async fn claim_submitting_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    current_revision: i64,
) -> laravel::Result<i64> {
    tx.query(
        "UPDATE filing_packages
         SET status = $1, revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $2 AND id = $3",
    )
    .bind(STATUS_SUBMITTING)
    .bind(firm_id)
    .bind(package_id)
    .update()
    .await?;
    Ok(current_revision + 1)
}

fn build_filing_request(
    locked: FilingPackage,
    case_state: LockedCaseState,
    manifest: VerifiedManifest,
    manual_receipt: Option<ManualReceiptInput>,
) -> FilingRequest {
    let specs = manifest
        .attachments
        .into_iter()
        .map(|(a, level)| build_attachment_spec(a, level))
        .collect();
    let case_is_sealed = case_state.effective_sealed();
    FilingRequest {
        firm_id: locked.firm_id,
        package_id: locked.id,
        case_is_sealed,
        case_confidentiality_level: case_state.confidentiality_level,
        case_instance: case_state.instance,
        case_phase: case_state.phase,
        cnj_digits: manifest.cnj_digits,
        court_code: locked.court_code,
        court_system: locked.court_system,
        petition_kind: locked.petition_kind,
        confirmation_sha256: manifest.confirmation_sha256,
        confirmed_by_user_id: manifest.confirmed_by_user_id,
        attachments: specs,
        manual_receipt,
    }
}

fn build_attachment_spec(att: FilingPackageAttachment, level: String) -> FilingAttachmentSpec {
    let label = att.resolved_label();
    let is_sealed = level == LEVEL_SIGILOSO || att.sealed_label_encrypted.is_some();
    FilingAttachmentSpec {
        vault_document_id: att.vault_document_id,
        position: att.position,
        role: att.role,
        label,
        is_sealed,
        confidentiality_level: level,
        document_sha256: att.document_sha256,
        size_bytes: att.size_bytes,
        mime_type: att.mime_type,
    }
}

fn verify_confirmation(package: &FilingPackage, actor: &User, is_manual: bool) -> laravel::Result<(i64, String)> {
    let (Some(confirmed_by), Some(sha)) = (package.confirmed_by_user_id, package.confirmation_sha256.clone()) else {
        return Err(invalid(
            "confirmation",
            "Confirme o pacote de peticionamento antes de protocolar.",
        ));
    };
    if !is_manual && package.handoff_requires_court_check {
        return Err(invalid(
            "handoff",
            "Houve tentativa anterior sem confirmação conclusiva. Registre que você conferiu no tribunal e não encontrou o protocolo antes de enviar automaticamente de novo.",
        ));
    }
    let valid_status = if is_manual {
        matches!(package.status.as_str(), STATUS_CONFIRMED | STATUS_HANDOFF_REQUIRED)
    } else {
        package.status == STATUS_CONFIRMED
    };
    if !valid_status {
        return Err(invalid(
            "confirmation",
            "Confirme o pacote de peticionamento antes de protocolar.",
        ));
    }
    verify_double_check(package, confirmed_by, actor.id)?;
    Ok((confirmed_by, sha))
}

fn verify_double_check(package: &FilingPackage, confirmed_by: i64, actor_id: i64) -> laravel::Result<()> {
    if !package.double_check_required {
        return Ok(());
    }
    let Some(reviewer_id) = package.double_checked_by_user_id else {
        return Err(invalid(
            "double_check",
            "Este pacote exige dupla checagem por outro advogado antes do protocolo.",
        ));
    };
    if reviewer_id == confirmed_by || reviewer_id == actor_id {
        return Err(laravel::abort_with(
            403,
            "Segregação de funções: a dupla checagem deve ser feita por outra pessoa.",
        ));
    }
    Ok(())
}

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
        return Err(("missing_protocol_number", err));
    }
    let enc = crypt::encrypt_string(trimmed).map_err(|err| ("protocol_encrypt_failed", err))?;
    Ok((trimmed, enc))
}

/// Persists `protocol_number_encrypted` on the claimed `submitting` row in its own transaction
/// BEFORE any receipt storage runs (never overwriting an already-saved protocol).
pub(super) async fn persist_claimed_protocol(
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    claimed_revision: i64,
    protocol_plain: &str,
    protocol_encrypted: &str,
) -> laravel::Result<ProtocolSaveState> {
    db::transaction(async |tx| {
        persist_claimed_protocol_tx(
            tx,
            firm_id,
            package_id,
            actor_id,
            claimed_revision,
            protocol_plain,
            protocol_encrypted,
        )
        .await
    })
    .await
}

async fn persist_claimed_protocol_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    claimed_revision: i64,
    protocol_plain: &str,
    protocol_encrypted: &str,
) -> laravel::Result<ProtocolSaveState> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    if locked.status != STATUS_SUBMITTING || locked.revision != claimed_revision {
        return Ok(ProtocolSaveState::ClaimLost);
    }
    let conflict_sha = if locked.protocol_unconfirmed {
        None
    } else {
        conflicting_protocol_sha256(locked.protocol_number_encrypted.as_deref(), protocol_plain)
    };
    tx.query(
        "UPDATE filing_packages
         SET protocol_number_encrypted = CASE
                 WHEN protocol_unconfirmed THEN $1
                 ELSE COALESCE(protocol_number_encrypted, $1)
             END,
             protocol_unconfirmed = FALSE,
             revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $2 AND id = $3",
    )
    .bind(protocol_encrypted)
    .bind(firm_id)
    .bind(package_id)
    .update()
    .await?;
    log_conflicting_protocol_tx(tx, firm_id, actor_id, package_id, conflict_sha).await?;
    Ok(ProtocolSaveState::Saved(claimed_revision + 1))
}

async fn log_conflicting_protocol_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_id: i64,
    package_id: i64,
    conflict_sha: Option<String>,
) -> laravel::Result<()> {
    let Some(sha) = conflict_sha else {
        return Ok(());
    };
    insert_activity_tx(
        tx,
        firm_id,
        actor_id,
        "filing_package.conflicting_protocol_received",
        "filing_package",
        package_id,
        json!({ "second_protocol_sha256": sha }),
    )
    .await
}

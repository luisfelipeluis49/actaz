//! Transactional state machine for assisted filing packages (#212, ADR 0079).

use laravel::db::{self, Transaction};
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::filing_package::{
    ATTACHMENT_ROLES, STATUS_CANCELLED, STATUS_CONFIRMED, STATUS_DRAFT, STATUS_READY_FOR_CONFIRMATION,
};
use crate::models::{Deadline, FilingPackage, FilingPackageAttachment, LEVEL_SIGILOSO, LegalCase, User};
use crate::services::court_filing::checklist::{compute_confirmed_manifest_sha256, evaluate_preflight};

use super::workflow_guards::{load_confirmed_attachments_tx, lock_case_and_package_checking_blockers_tx};
use super::workflow_helpers::{
    check_revision, classify_cnj_fields, ensure_confirmable, insert_attachment_row, insert_package_row,
    invalidate_confirmation, load_attachable_document, load_preflight_attachments, lock_package, log_package_event,
    next_attachment_position, parse_package_cnj_digits, prepare_attachment_label, prepare_stored_metadata,
    reject_submitting, reject_terminal, resolve_attachment_label, resolve_cnj_input, validate_create_input,
};

pub use super::workflow_attempts::{court_time_for, court_time_of, other_court_numbers};
pub use super::workflow_detached::{submit_filing_detached, submit_filing_detached_with_storage};
pub use super::workflow_entry::{
    RECEIPT_STORAGE_TIMEOUT_SECS, SUBMIT_TIMEOUT_SECS, SubmitLimits, submit_filing, submit_filing_with_limits,
    submit_filing_with_storage, submit_filing_with_timeout,
};
pub use super::workflow_outcome::SubmitOutcome;
pub use super::workflow_storage::{ReceiptStorage, VaultReceiptStorage};
pub use super::workflow_unsaved::{UnsavedAnswer, recover_unsaved_answers};

pub struct CreatePackageInput {
    pub title: String,
    pub cnj_number: Option<String>,
    pub petition_kind: String,
    pub deadline_id: Option<i64>,
    pub classe_processual: Option<String>,
    pub assunto_processual: Option<String>,
    pub notes: Option<String>,
    pub double_check_required: bool,
}

pub struct AttachDocumentInput {
    pub vault_document_id: i64,
    pub role: String,
    pub label: Option<String>,
}

pub async fn create_package(
    legal_case: &LegalCase,
    actor: &User,
    input: CreatePackageInput,
) -> laravel::Result<FilingPackage> {
    validate_create_input(legal_case, &input).await?;
    let cnj_raw = resolve_cnj_input(legal_case, input.cnj_number.as_deref())?;
    let (normalized_cnj, court_code, court_system) = classify_cnj_fields(&cnj_raw);
    let stored = prepare_stored_metadata(legal_case.is_sealed, &input, &normalized_cnj)?;

    let package_id = db::transaction(async |tx| {
        insert_package_row(tx, legal_case, actor, &input, &stored, &court_code, &court_system).await
    })
    .await?;

    log_package_event(
        legal_case.firm_id,
        actor.id,
        "filing_package.created",
        package_id,
        json!({ "legal_case_id": legal_case.id, "deadline_id": input.deadline_id }),
    )
    .await?;

    FilingPackage::find_or_fail(package_id).await
}

pub async fn attach_document(
    package: &FilingPackage,
    legal_case: &LegalCase,
    actor: &User,
    input: AttachDocumentInput,
) -> laravel::Result<(FilingPackage, FilingPackageAttachment)> {
    if !ATTACHMENT_ROLES.contains(&input.role.as_str()) {
        return Err(invalid("role", "Selecione um papel de anexo válido."));
    }
    let doc = load_attachable_document(legal_case, actor, input.vault_document_id).await?;
    let label_text = resolve_attachment_label(&doc, input.label.as_deref())?;
    let encrypt_label = legal_case.is_sealed || doc.confidentiality_level == LEVEL_SIGILOSO;
    let (plain_label, sealed_label) = prepare_attachment_label(encrypt_label, &label_text)?;

    let labels = (plain_label, sealed_label);
    let attachment_id = db::transaction(async |tx| {
        attach_document_tx(tx, package.firm_id, package.id, &doc, &input.role, &labels).await
    })
    .await?;

    log_package_event(
        package.firm_id,
        actor.id,
        "filing_package.attachment_added",
        package.id,
        json!({ "attachment_id": attachment_id, "vault_document_id": doc.id, "role": input.role }),
    )
    .await?;

    Ok((
        FilingPackage::find_or_fail(package.id).await?,
        FilingPackageAttachment::find_or_fail(attachment_id).await?,
    ))
}

async fn attach_document_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    doc: &crate::models::VaultDocument,
    role: &str,
    (plain_label, sealed_label): &(String, Option<String>),
) -> laravel::Result<i64> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    reject_terminal(&locked)?;
    reject_submitting(&locked)?;
    let pos = next_attachment_position(tx, locked.firm_id, locked.id).await?;
    let att_id = insert_attachment_row(tx, &locked, doc, role, pos, plain_label, sealed_label.as_deref()).await?;
    invalidate_confirmation(tx, locked.firm_id, locked.id).await?;
    Ok(att_id)
}

pub async fn remove_attachment(
    package: &FilingPackage,
    actor: &User,
    attachment_id: i64,
) -> laravel::Result<FilingPackage> {
    db::transaction(async |tx| {
        let locked = lock_package(tx, package.firm_id, package.id).await?;
        reject_terminal(&locked)?;
        reject_submitting(&locked)?;
        let deleted = tx
            .query("DELETE FROM filing_package_attachments WHERE firm_id = $1 AND filing_package_id = $2 AND id = $3")
            .bind(locked.firm_id)
            .bind(locked.id)
            .bind(attachment_id)
            .delete()
            .await?;
        if deleted == 0 {
            return Err(laravel::abort(404));
        }
        invalidate_confirmation(tx, locked.firm_id, locked.id).await
    })
    .await?;

    log_package_event(
        package.firm_id,
        actor.id,
        "filing_package.attachment_removed",
        package.id,
        json!({ "attachment_id": attachment_id }),
    )
    .await?;

    FilingPackage::find_or_fail(package.id).await
}

pub async fn run_preflight(package: &FilingPackage, actor: &User) -> laravel::Result<FilingPackage> {
    let passed = db::transaction(async |tx| run_preflight_tx(tx, package.firm_id, package.id).await).await?;
    log_package_event(
        package.firm_id,
        actor.id,
        "filing_package.preflight_checked",
        package.id,
        json!({ "passed": passed }),
    )
    .await?;
    FilingPackage::find_or_fail(package.id).await
}

/// A cancelled deadline gets no receipt (#519), so the report must not promise it.
async fn linked_deadline_stands(package: &FilingPackage) -> laravel::Result<bool> {
    let Some(deadline_id) = package.deadline_id else {
        return Ok(false);
    };
    Deadline::query()
        .filter(Deadline::id.eq(deadline_id) & Deadline::firm_id.eq(package.firm_id) & Deadline::cancelled_at.is_null())
        .exists()
        .await
}

async fn run_preflight_tx(tx: &mut Transaction<'_>, firm_id: i64, package_id: i64) -> laravel::Result<bool> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    reject_terminal(&locked)?;
    reject_submitting(&locked)?;
    let meta = locked.resolved_metadata()?;
    let attachments = load_preflight_attachments(tx, locked.firm_id, locked.id).await?;
    let has_deadline = linked_deadline_stands(&locked).await?;
    let report = evaluate_preflight(&meta.cnj_number, &locked.petition_kind, &attachments, has_deadline);
    let next_status = if report.passed {
        STATUS_READY_FOR_CONFIRMATION
    } else {
        STATUS_DRAFT
    };
    let report_json = serde_json::to_value(&report).map_err(|_| laravel::abort(500))?;
    tx.query(
        "UPDATE filing_packages
         SET preflight_passed = $1, preflight_report = $2, status = $3,
             court_code = $4, court_system = $5,
             confirmed_by_user_id = NULL, confirmed_at = NULL, confirmation_sha256 = NULL,
             double_checked_by_user_id = NULL, double_checked_at = NULL,
             revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $6 AND id = $7",
    )
    .bind(report.passed)
    .bind(report_json)
    .bind(next_status)
    .bind(&report.court_code)
    .bind(report.court_system)
    .bind(locked.firm_id)
    .bind(locked.id)
    .update()
    .await?;
    Ok(report.passed)
}

pub async fn confirm_package(
    package: &FilingPackage,
    actor: &User,
    expected_revision: i64,
    acknowledge_content: bool,
    double_check_override: Option<bool>,
) -> laravel::Result<FilingPackage> {
    if !acknowledge_content {
        return Err(invalid(
            "acknowledge_content",
            "É obrigatório confirmar expressamente o conteúdo da petição e dos anexos antes de protocolar.",
        ));
    }
    let (manifest, require_double) = db::transaction(async |tx| {
        confirm_package_tx(
            tx,
            package.firm_id,
            package.legal_case_id,
            package.id,
            actor.id,
            expected_revision,
            double_check_override,
        )
        .await
    })
    .await?;

    log_package_event(
        package.firm_id,
        actor.id,
        "filing_package.confirmed",
        package.id,
        json!({ "confirmation_sha256": manifest, "double_check_required": require_double }),
    )
    .await?;
    FilingPackage::find_or_fail(package.id).await
}

async fn confirm_package_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    legal_case_id: i64,
    package_id: i64,
    actor_id: i64,
    expected_revision: i64,
    double_check_override: Option<bool>,
) -> laravel::Result<(String, bool)> {
    let (case_state, locked) =
        lock_case_and_package_checking_blockers_tx(tx, firm_id, legal_case_id, package_id).await?;
    reject_terminal(&locked)?;
    reject_submitting(&locked)?;
    check_revision(&locked, expected_revision)?;
    ensure_confirmable(&locked)?;
    let cnj_digits = parse_package_cnj_digits(&locked)?;
    let confirmed = load_confirmed_attachments_tx(tx, locked.firm_id, locked.id, false).await?;
    let manifest = compute_confirmed_manifest_sha256(
        &cnj_digits,
        &locked.court_code,
        &locked.petition_kind,
        case_state.effective_sealed(),
        &case_state.confidentiality_level,
        case_state.instance.as_deref(),
        &confirmed.inputs,
    );
    let require_double = locked.double_check_required || double_check_override.unwrap_or(false);
    update_confirmed_row_tx(tx, locked.firm_id, locked.id, actor_id, &manifest, require_double).await?;
    Ok((manifest, require_double))
}

async fn update_confirmed_row_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    manifest: &str,
    require_double: bool,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE filing_packages
         SET status = $1, confirmed_by_user_id = $2, confirmed_at = NOW(),
             confirmation_sha256 = $3, double_check_required = $4,
             double_checked_by_user_id = NULL, double_checked_at = NULL,
             revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $5 AND id = $6",
    )
    .bind(STATUS_CONFIRMED)
    .bind(actor_id)
    .bind(manifest)
    .bind(require_double)
    .bind(firm_id)
    .bind(package_id)
    .update()
    .await?;
    Ok(())
}

pub async fn double_check_package(
    package: &FilingPackage,
    actor: &User,
    expected_revision: i64,
) -> laravel::Result<FilingPackage> {
    db::transaction(async |tx| double_check_tx(tx, package.firm_id, package.id, actor.id, expected_revision).await)
        .await?;
    log_package_event(
        package.firm_id,
        actor.id,
        "filing_package.double_checked",
        package.id,
        json!({}),
    )
    .await?;
    FilingPackage::find_or_fail(package.id).await
}

async fn double_check_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    actor_id: i64,
    expected_revision: i64,
) -> laravel::Result<()> {
    let locked = lock_package(tx, firm_id, package_id).await?;
    reject_terminal(&locked)?;
    reject_submitting(&locked)?;
    check_revision(&locked, expected_revision)?;
    ensure_double_checkable(&locked, actor_id)?;
    tx.query(
        "UPDATE filing_packages
         SET double_checked_by_user_id = $1, double_checked_at = NOW(),
             revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $2 AND id = $3",
    )
    .bind(actor_id)
    .bind(locked.firm_id)
    .bind(locked.id)
    .update()
    .await?;
    Ok(())
}

fn ensure_double_checkable(locked: &FilingPackage, actor_id: i64) -> laravel::Result<()> {
    if locked.status != STATUS_CONFIRMED {
        return Err(invalid(
            "status",
            "O pacote precisa estar confirmado antes da dupla checagem.",
        ));
    }
    if !locked.double_check_required {
        return Err(invalid("status", "Este pacote não exige dupla checagem prévia."));
    }
    let Some(confirmed_by) = locked.confirmed_by_user_id else {
        return Err(invalid(
            "status",
            "O pacote precisa estar confirmado antes da dupla checagem.",
        ));
    };
    if confirmed_by == actor_id {
        return Err(laravel::abort_with(
            403,
            "Segregação de funções: quem confirmou o pacote não pode realizar a própria dupla checagem.",
        ));
    }
    Ok(())
}

pub async fn cancel_package(
    package: &FilingPackage,
    actor: &User,
    expected_revision: i64,
) -> laravel::Result<FilingPackage> {
    db::transaction(async |tx| {
        let locked = lock_package(tx, package.firm_id, package.id).await?;
        reject_terminal(&locked)?;
        reject_submitting(&locked)?;
        check_revision(&locked, expected_revision)?;
        if locked.handoff_requires_court_check && locked.protocol_number_encrypted.is_some() && !locked.protocol_unconfirmed {
            return Err(invalid(
                "status",
                "Este pacote já recebeu um número de protocolo confirmado pelo tribunal e não pode ser cancelado. Confira no tribunal e registre o comprovante manualmente.",
            ));
        }
        tx.query("UPDATE filing_packages SET status = $1, revision = revision + 1, updated_at = NOW() WHERE firm_id = $2 AND id = $3")
            .bind(STATUS_CANCELLED)
            .bind(locked.firm_id)
            .bind(locked.id)
            .update()
            .await?;
        Ok(())
    })
    .await?;

    log_package_event(
        package.firm_id,
        actor.id,
        "filing_package.cancelled",
        package.id,
        json!({}),
    )
    .await?;
    FilingPackage::find_or_fail(package.id).await
}

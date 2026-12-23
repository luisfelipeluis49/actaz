//! Shared transactional and metadata helpers for `court_filing::workflow`.

use laravel::crypt;
use laravel::db::Transaction;

use crate::models::deadline_workflow::invalid;
use crate::models::filing_package::{
    PETITION_KINDS, SEALED_ATTACHMENT_PLACEHOLDER, SEALED_PACKAGE_PLACEHOLDER, STATUS_DRAFT, STATUS_FILED,
    STATUS_HANDOFF_REQUIRED, STATUS_READY_FOR_CONFIRMATION, STATUS_SUBMITTING, SealedFilingPackageMetadata,
};
use crate::models::{
    Deadline, FilingPackage, FilingPackageAttachment, LegalCase, User, VaultDocument, record_activity,
};
use crate::services::court_filing::checklist::{PreflightAttachmentInput, profile_for_cnj};
use crate::services::court_filing::workflow::CreatePackageInput;
use crate::support::cnj::CnjNumber;

pub(super) struct StoredMetadata {
    pub title: String,
    pub cnj_number: String,
    pub classe_processual: Option<String>,
    pub assunto_processual: Option<String>,
    pub notes: Option<String>,
    pub sealed_metadata_encrypted: Option<String>,
}

/// Lock order invariant across `court_filing`: whenever a transaction locks both `legal_cases`
/// and `filing_packages`, it MUST lock the `legal_cases` row (`FOR UPDATE`, firm-scoped) FIRST,
/// and then lock `filing_packages` (`FOR UPDATE`). No transaction ever locks `legal_cases` after
/// `filing_packages`.
pub(super) async fn lock_case_and_package_checking_blockers_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    legal_case_id: i64,
    package_id: i64,
) -> laravel::Result<FilingPackage> {
    let case_exists = tx
        .query("SELECT id FROM legal_cases WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(legal_case_id)
        .scalar::<i64>()
        .await?;
    if case_exists.is_none() {
        return Err(laravel::abort(404));
    }
    let locked = lock_package(tx, firm_id, package_id).await?;
    if locked.legal_case_id != legal_case_id {
        return Err(laravel::abort(404));
    }
    ensure_no_other_case_blocker_tx(tx, firm_id, legal_case_id, package_id).await?;
    Ok(locked)
}

async fn ensure_no_other_case_blocker_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    legal_case_id: i64,
    exclude_package_id: i64,
) -> laravel::Result<()> {
    let blocker_status = tx
        .query(
            "SELECT status FROM filing_packages
             WHERE firm_id = $1 AND legal_case_id = $2 AND id <> $3
               AND (
                 (handoff_requires_court_check = TRUE AND status <> $4)
                 OR status = $5
               )
             LIMIT 1",
        )
        .bind(firm_id)
        .bind(legal_case_id)
        .bind(exclude_package_id)
        .bind(STATUS_FILED)
        .bind(STATUS_SUBMITTING)
        .scalar::<String>()
        .await?;
    match blocker_status.as_deref() {
        Some(STATUS_SUBMITTING) => Err(invalid(
            "handoff",
            "Este processo já possui outro pacote em protocolo no momento. Aguarde a conclusão antes de continuar.",
        )),
        Some(_) => Err(invalid(
            "handoff",
            "Este processo possui outro pacote com envio inconclusivo ainda sem conferência no tribunal (inclusive cancelado). Registre a conferência no tribunal antes de continuar.",
        )),
        None => Ok(()),
    }
}

pub(super) async fn lock_package(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
) -> laravel::Result<FilingPackage> {
    tx.query("SELECT * FROM filing_packages WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(package_id)
        .select_as::<FilingPackage>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(404))
}

/// Recovery escape hatch: any flagged package holding a court-returned protocol number that is
/// not `filed` or `submitting` may record its manual receipt even without a valid confirmation,
/// preventing two flagged packages on the same case from deadlocking each other (#436).
pub(super) fn is_flagged_protocol_recovery(package: &FilingPackage) -> bool {
    package.handoff_requires_court_check
        && package.protocol_number_encrypted.is_some()
        && !matches!(package.status.as_str(), STATUS_FILED | STATUS_SUBMITTING)
}

/// Normalizes a protocol number to lowercase alphanumerics so formatting differences
/// (spaces, dots, dashes, slashes, case) compare equal (#436).
pub(super) fn normalized_protocol_key(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Computes the SHA-256 hex digest of a plaintext protocol number for audit logs (never logs plaintext).
pub(super) fn protocol_sha256(plain: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(plain.trim().as_bytes()))
}

/// Returns `Some(sha256(incoming))` when `existing_plain` (decrypted from `Encrypted<String>`)
/// holds a different protocol than `incoming_plain` (ignoring spaces, punctuation, and case).
pub(super) fn conflicting_protocol_sha256(existing_plain: Option<&String>, incoming_plain: &str) -> Option<String> {
    let existing = existing_plain?;
    if normalized_protocol_key(existing) == normalized_protocol_key(incoming_plain) {
        return None;
    }
    Some(protocol_sha256(incoming_plain))
}

pub(super) fn reject_terminal(package: &FilingPackage) -> laravel::Result<()> {
    if package.is_terminal() {
        return Err(invalid(
            "status",
            "Este pacote de peticionamento já foi encerrado e não aceita alterações.",
        ));
    }
    Ok(())
}

pub(super) fn reject_submitting(package: &FilingPackage) -> laravel::Result<()> {
    if package.status == STATUS_SUBMITTING {
        return Err(laravel::abort_with(
            409,
            "O pacote está em protocolo no momento. Aguarde a conclusão antes de alterar.",
        ));
    }
    Ok(())
}

pub(super) fn parse_package_cnj_digits(package: &FilingPackage) -> laravel::Result<String> {
    let meta = package.resolved_metadata()?;
    CnjNumber::parse(&meta.cnj_number)
        .map(|c| c.raw_digits())
        .map_err(|_| invalid("cnj_number", "Número CNJ inválido para protocolo."))
}

pub(super) fn check_revision(package: &FilingPackage, expected: i64) -> laravel::Result<()> {
    if package.revision != expected {
        return Err(laravel::abort_with(
            409,
            "O pacote foi atualizado em outra aba. Recarregue a página antes de continuar.",
        ));
    }
    Ok(())
}

pub(super) fn ensure_confirmable(package: &FilingPackage) -> laravel::Result<()> {
    let valid_state = matches!(
        package.status.as_str(),
        STATUS_READY_FOR_CONFIRMATION | STATUS_HANDOFF_REQUIRED
    );
    if !package.preflight_passed || !valid_state {
        return Err(invalid(
            "status",
            "Execute e aprove a conferência prévia (pre-check) antes de confirmar o pacote.",
        ));
    }
    Ok(())
}

pub(super) async fn load_preflight_attachments(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
) -> laravel::Result<Vec<PreflightAttachmentInput>> {
    let rows = tx
        .query(
            "SELECT * FROM filing_package_attachments
             WHERE firm_id = $1 AND filing_package_id = $2
             ORDER BY position ASC, id ASC",
        )
        .bind(firm_id)
        .bind(package_id)
        .select_as::<FilingPackageAttachment>()
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| PreflightAttachmentInput {
            position: row.position,
            role: row.role,
            mime_type: row.mime_type,
            size_bytes: row.size_bytes,
            document_sha256: row.document_sha256,
        })
        .collect())
}

pub(super) async fn log_package_event(
    firm_id: i64,
    actor_id: i64,
    action: &str,
    package_id: i64,
    metadata: serde_json::Value,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(actor_id),
        action,
        Some("filing_package"),
        Some(package_id),
        metadata,
    )
    .await?;
    Ok(())
}

pub(super) async fn insert_activity_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_id: i64,
    action: &str,
    subject_type: &str,
    subject_id: i64,
    metadata: serde_json::Value,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO activity_log (firm_id, user_id, action, subject_type, subject_id, subject_key, metadata, created_at)
         VALUES ($1, $2, $3, $4, $5, NULL, $6, NOW())",
    )
    .bind(firm_id)
    .bind(actor_id)
    .bind(action)
    .bind(subject_type)
    .bind(subject_id)
    .bind(metadata)
    .insert()
    .await?;
    Ok(())
}

pub(super) async fn validate_create_input(legal_case: &LegalCase, input: &CreatePackageInput) -> laravel::Result<()> {
    let title = input.title.trim();
    if title.is_empty() || title.chars().count() > 255 {
        return Err(invalid("title", "Informe um título válido com até 255 caracteres."));
    }
    if !PETITION_KINDS.contains(&input.petition_kind.as_str()) {
        return Err(invalid("petition_kind", "Selecione um tipo de petição válido."));
    }
    if let Some(deadline_id) = input.deadline_id {
        let exists = Deadline::query()
            .filter(
                Deadline::id.eq(deadline_id)
                    & Deadline::firm_id.eq(legal_case.firm_id)
                    & Deadline::legal_case_id.eq(legal_case.id),
            )
            .exists()
            .await?;
        if !exists {
            return Err(invalid(
                "deadline_id",
                "O prazo selecionado não pertence a este processo.",
            ));
        }
    }
    Ok(())
}

pub(super) fn resolve_cnj_input(legal_case: &LegalCase, override_cnj: Option<&str>) -> String {
    if let Some(raw) = override_cnj.map(str::trim).filter(|s| !s.is_empty()) {
        return raw.to_string();
    }
    legal_case.text().case_number.unwrap_or_default()
}

pub(super) fn classify_cnj_fields(cnj_raw: &str) -> (String, String, String) {
    match CnjNumber::parse(cnj_raw) {
        Ok(cnj) => {
            let profile = profile_for_cnj(&cnj);
            (cnj.to_string(), profile.court_code, profile.court_system.to_string())
        }
        Err(_) => (cnj_raw.trim().to_string(), "0.00".to_string(), "other".to_string()),
    }
}

pub(super) fn prepare_stored_metadata(
    sealed: bool,
    input: &CreatePackageInput,
    normalized_cnj: &str,
) -> laravel::Result<StoredMetadata> {
    let title = input.title.trim().to_string();
    let classe = trim_opt(input.classe_processual.as_deref());
    let assunto = trim_opt(input.assunto_processual.as_deref());
    let notes = trim_opt(input.notes.as_deref());
    if sealed {
        let payload = SealedFilingPackageMetadata {
            title,
            cnj_number: normalized_cnj.to_string(),
            classe_processual: classe,
            assunto_processual: assunto,
            notes,
        };
        let encoded = serde_json::to_string(&payload).map_err(|_| laravel::abort(500))?;
        return Ok(StoredMetadata {
            title: SEALED_PACKAGE_PLACEHOLDER.to_string(),
            cnj_number: String::new(),
            classe_processual: None,
            assunto_processual: None,
            notes: None,
            sealed_metadata_encrypted: Some(crypt::encrypt_string(&encoded)?),
        });
    }
    Ok(StoredMetadata {
        title,
        cnj_number: normalized_cnj.to_string(),
        classe_processual: classe,
        assunto_processual: assunto,
        notes,
        sealed_metadata_encrypted: None,
    })
}

pub(super) async fn insert_package_row(
    tx: &mut Transaction<'_>,
    legal_case: &LegalCase,
    actor: &User,
    input: &CreatePackageInput,
    stored: &StoredMetadata,
    court_code: &str,
    court_system: &str,
) -> laravel::Result<i64> {
    tx.query(
        "INSERT INTO filing_packages (
            firm_id, legal_case_id, deadline_id, title, cnj_number, court_code, court_system,
            petition_kind, classe_processual, assunto_processual, notes, sealed_metadata_encrypted,
            status, double_check_required, created_by_user_id, created_at, updated_at
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,NOW(),NOW())
        RETURNING id",
    )
    .bind(legal_case.firm_id)
    .bind(legal_case.id)
    .bind(input.deadline_id)
    .bind(&stored.title)
    .bind(&stored.cnj_number)
    .bind(court_code)
    .bind(court_system)
    .bind(&input.petition_kind)
    .bind(&stored.classe_processual)
    .bind(&stored.assunto_processual)
    .bind(&stored.notes)
    .bind(&stored.sealed_metadata_encrypted)
    .bind(STATUS_DRAFT)
    .bind(input.double_check_required)
    .bind(actor.id)
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

pub(super) async fn load_attachable_document(
    legal_case: &LegalCase,
    actor: &User,
    vault_document_id: i64,
) -> laravel::Result<VaultDocument> {
    let doc = VaultDocument::query()
        .filter(
            VaultDocument::id.eq(vault_document_id)
                & VaultDocument::firm_id.eq(legal_case.firm_id)
                & VaultDocument::deleted_at.is_null()
                & VaultDocument::erased_at.is_null(),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !doc.is_visible_to(actor).await? {
        return Err(laravel::abort(404));
    }
    if let Some(doc_case_id) = doc.legal_case_id
        && doc_case_id != legal_case.id
    {
        return Err(invalid(
            "vault_document_id",
            "O documento selecionado pertence a outro processo.",
        ));
    }
    Ok(doc)
}

pub(super) fn resolve_attachment_label(doc: &VaultDocument, explicit: Option<&str>) -> laravel::Result<String> {
    if let Some(text) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        if text.chars().count() > 255 {
            return Err(invalid("label", "O rótulo do anexo deve ter até 255 caracteres."));
        }
        return Ok(text.to_string());
    }
    crate::services::vault::title(doc)
}

pub(super) fn prepare_attachment_label(sealed: bool, label: &str) -> laravel::Result<(String, Option<String>)> {
    if sealed {
        return Ok((
            SEALED_ATTACHMENT_PLACEHOLDER.to_string(),
            Some(crypt::encrypt_string(label)?),
        ));
    }
    Ok((label.to_string(), None))
}

pub(super) async fn next_attachment_position(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
) -> laravel::Result<i32> {
    let max_pos = tx
        .query(
            "SELECT COALESCE(MAX(position), 0) FROM filing_package_attachments
             WHERE firm_id = $1 AND filing_package_id = $2",
        )
        .bind(firm_id)
        .bind(package_id)
        .scalar::<i32>()
        .await?
        .unwrap_or(0);
    Ok(max_pos + 1)
}

pub(super) async fn insert_attachment_row(
    tx: &mut Transaction<'_>,
    package: &FilingPackage,
    doc: &VaultDocument,
    role: &str,
    position: i32,
    plain_label: &str,
    sealed_label: Option<&str>,
) -> laravel::Result<i64> {
    tx.query(
        "INSERT INTO filing_package_attachments (
            firm_id, filing_package_id, vault_document_id, role, position, label,
            sealed_label_encrypted, document_sha256, size_bytes, mime_type, created_at
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,NOW())
        RETURNING id",
    )
    .bind(package.firm_id)
    .bind(package.id)
    .bind(doc.id)
    .bind(role)
    .bind(position)
    .bind(plain_label)
    .bind(sealed_label)
    .bind(&doc.sha256)
    .bind(doc.size_bytes)
    .bind(&doc.mime_type)
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

pub(super) async fn invalidate_confirmation(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE filing_packages
         SET status = $1, preflight_passed = FALSE,
             confirmed_by_user_id = NULL, confirmed_at = NULL, confirmation_sha256 = NULL,
             double_checked_by_user_id = NULL, double_checked_at = NULL,
             revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $2 AND id = $3",
    )
    .bind(STATUS_DRAFT)
    .bind(firm_id)
    .bind(package_id)
    .update()
    .await?;
    Ok(())
}

fn trim_opt(value: Option<&str>) -> Option<String> {
    value.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

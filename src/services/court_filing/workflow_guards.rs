//! Case-level locking, secrecy/attachment checks, and automated-claim guards (#436, #457).

use std::collections::HashMap;

use laravel::db::Transaction;

use crate::models::deadline_workflow::invalid;
use crate::models::filing_credential::{KIND_A1_PFX, STATUS_ACTIVE};
use crate::models::filing_package::{STATUS_FILED, STATUS_SUBMITTING};
use crate::models::{FilingPackage, FilingPackageAttachment, LEVEL_NORMAL, LEVEL_SIGILOSO};
use crate::services::court_filing::checklist::ConfirmedAttachmentInput;
use crate::services::court_filing::mni_endpoints::{CourtInstance, mni_endpoint_entry_for_instance};
use crate::services::court_filing::workflow_claim::load_attachment_rows;
use crate::services::court_filing::workflow_helpers::lock_package;

/// Current secrecy and instance state read directly from the locked `legal_cases` row inside a tx (#457).
#[derive(Clone, Debug)]
pub(super) struct LockedCaseState {
    pub is_sealed: bool,
    pub confidentiality_level: String,
    pub instance: Option<String>,
    pub phase: Option<String>,
}

impl LockedCaseState {
    /// Single secrecy expression shared by confirmation hashing, claim verification, and MNI sends (#457).
    pub(super) fn effective_sealed(&self) -> bool {
        self.is_sealed || self.confidentiality_level == LEVEL_SIGILOSO
    }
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
) -> laravel::Result<(LockedCaseState, FilingPackage)> {
    let case_state = lock_case_state_tx(tx, firm_id, legal_case_id).await?;
    let locked = lock_package(tx, firm_id, package_id).await?;
    if locked.legal_case_id != legal_case_id {
        return Err(laravel::abort(404));
    }
    ensure_no_other_case_blocker_tx(tx, firm_id, legal_case_id, package_id).await?;
    Ok((case_state, locked))
}

pub(super) async fn lock_case_state_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    legal_case_id: i64,
) -> laravel::Result<LockedCaseState> {
    let row = tx
        .query(
            "SELECT is_sealed, confidentiality_level, instance, phase
             FROM legal_cases WHERE firm_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(firm_id)
        .bind(legal_case_id)
        .select_as::<(bool, String, Option<String>, Option<String>)>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(LockedCaseState {
        is_sealed: row.0,
        confidentiality_level: row.1,
        instance: row.2,
        phase: row.3,
    })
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

/// Checks automated-channel invariants inside the claim transaction (#457):
/// 1. Refuses `peticao_inicial` until `dadosBasicos` is implemented.
/// 2. Refuses unknown instance, appeal phase on first instance, or court without a matching instance entry.
/// 3. Re-checks the firm's A1 custody opt-in inside the transaction when using an A1 credential.
pub(super) async fn enforce_automated_claim_guards_tx(
    tx: &mut Transaction<'_>,
    case_state: &LockedCaseState,
    locked: &FilingPackage,
    actor_id: i64,
    credential_id: Option<i64>,
) -> laravel::Result<()> {
    if locked.petition_kind == "peticao_inicial" {
        return Err(invalid(
            "petition_kind",
            "Petição inicial exige distribuição com dados básicos e ainda não é suportada no protocolo automatizado. Use o Peticionamento Assistido.",
        ));
    }
    verify_case_instance_for_automated_claim(case_state, &locked.court_code)?;
    verify_firm_a1_opt_in_tx(tx, locked.firm_id, actor_id, credential_id).await
}

fn verify_case_instance_for_automated_claim(case_state: &LockedCaseState, court_code: &str) -> laravel::Result<()> {
    let Some(instance) = CourtInstance::parse(case_state.instance.as_deref()) else {
        return Err(invalid(
            "instance",
            "A instância do processo (1º grau, 2º grau ou tribunal superior) não está informada. Defina a instância ou use o Peticionamento Assistido.",
        ));
    };
    let on_appeal = case_state.phase.as_deref().map(str::trim) == Some("appeal");
    if on_appeal && instance == CourtInstance::First {
        return Err(invalid(
            "instance",
            "Processo em grau recursal: o protocolo automatizado não está disponível para recursos sem endpoint de 2º grau homologado. Use o Peticionamento Assistido.",
        ));
    }
    if mni_endpoint_entry_for_instance(court_code, instance).is_none() {
        return Err(invalid(
            "instance",
            "Este tribunal não possui endpoint MNI configurado para a instância deste processo. Use o Peticionamento Assistido.",
        ));
    }
    Ok(())
}

async fn verify_firm_a1_opt_in_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_id: i64,
    credential_id: Option<i64>,
) -> laravel::Result<()> {
    let cred_kind = load_selected_credential_kind_tx(tx, firm_id, actor_id, credential_id).await?;
    if cred_kind.as_deref() != Some(KIND_A1_PFX) {
        return Ok(());
    }
    let enabled = tx
        .query("SELECT court_filing_a1_custody_enabled FROM firms WHERE id = $1")
        .bind(firm_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if !enabled {
        return Err(invalid(
            "credential_id",
            "A custódia de certificado A1 está desabilitada para o escritório. Habilite novamente ou use o Peticionamento Assistido.",
        ));
    }
    Ok(())
}

async fn load_selected_credential_kind_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_id: i64,
    credential_id: Option<i64>,
) -> laravel::Result<Option<String>> {
    if let Some(id) = credential_id {
        return tx
            .query(
                "SELECT kind FROM filing_credentials
                 WHERE firm_id = $1 AND user_id = $2 AND id = $3 AND status = $4",
            )
            .bind(firm_id)
            .bind(actor_id)
            .bind(id)
            .bind(STATUS_ACTIVE)
            .scalar::<String>()
            .await;
    }
    tx.query(
        "SELECT kind FROM filing_credentials
         WHERE firm_id = $1 AND user_id = $2 AND status = $3
         ORDER BY CASE WHEN kind = 'cloud_a3' THEN 0 ELSE 1 END, id DESC
         LIMIT 1",
    )
    .bind(firm_id)
    .bind(actor_id)
    .bind(STATUS_ACTIVE)
    .scalar::<String>()
    .await
}

pub(super) struct ConfirmedAttachments {
    pub paired: Vec<(FilingPackageAttachment, String)>,
    pub inputs: Vec<ConfirmedAttachmentInput>,
    pub had_missing_vault_doc: bool,
}

/// Loads all package attachments together with their CURRENT `vault_documents.confidentiality_level`
/// inside the active transaction (#457). Fails when any non-manual/non-recovery document was deleted.
pub(super) async fn load_confirmed_attachments_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    package_id: i64,
    allow_missing_vault_doc: bool,
) -> laravel::Result<ConfirmedAttachments> {
    let rows = load_attachment_rows(tx, firm_id, package_id).await?;
    let levels = load_vault_confidentiality_map_tx(tx, firm_id, &rows).await?;
    let mut paired = Vec::with_capacity(rows.len());
    let mut inputs = Vec::with_capacity(rows.len());
    let mut had_missing_vault_doc = false;
    for row in rows {
        let (level, missing) = resolve_doc_level(&levels, row.vault_document_id, allow_missing_vault_doc)?;
        had_missing_vault_doc |= missing;
        inputs.push(ConfirmedAttachmentInput {
            position: row.position,
            role: row.role.clone(),
            document_sha256: row.document_sha256.clone(),
            size_bytes: row.size_bytes,
            confidentiality_level: level.clone(),
        });
        paired.push((row, level));
    }
    Ok(ConfirmedAttachments {
        paired,
        inputs,
        had_missing_vault_doc,
    })
}

fn resolve_doc_level(
    levels: &HashMap<i64, String>,
    vault_document_id: i64,
    allow_missing: bool,
) -> laravel::Result<(String, bool)> {
    if let Some(lvl) = levels.get(&vault_document_id) {
        return Ok((lvl.clone(), false));
    }
    if allow_missing {
        return Ok((LEVEL_NORMAL.to_string(), true));
    }
    Err(invalid(
        "attachments",
        "Um documento anexado não está mais disponível no Cofre. Revise os anexos e confirme novamente.",
    ))
}

async fn load_vault_confidentiality_map_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    rows: &[FilingPackageAttachment],
) -> laravel::Result<HashMap<i64, String>> {
    let mut map = HashMap::with_capacity(rows.len());
    for row in rows {
        if map.contains_key(&row.vault_document_id) {
            continue;
        }
        let level = tx
            .query(
                "SELECT confidentiality_level FROM vault_documents
                 WHERE firm_id = $1 AND id = $2 AND deleted_at IS NULL AND erased_at IS NULL",
            )
            .bind(firm_id)
            .bind(row.vault_document_id)
            .scalar::<String>()
            .await?;
        if let Some(lvl) = level {
            map.insert(row.vault_document_id, lvl);
        }
    }
    Ok(map)
}

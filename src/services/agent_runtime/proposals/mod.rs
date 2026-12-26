//! Proposed actions for ERP agents (#53, ADR 0050).
//!
//! Agents never execute mutations directly. Proposal tools record encrypted `AgentProposal`
//! rows (`status = 'pending'`). Approving a proposal executes the underlying ERP action as the
//! approving user inside a single database transaction, enforcing the target model's policy,
//! sealed-case rules, idempotency (`FOR UPDATE` + `status = 'pending'`), and audit logging.

use std::sync::Arc;

use laravel::auth::Authorizable;
use laravel::db;
use laravel::model::create;
use laravel::queue;
use laravel::storage;
use laravel::time::civil;
use laravel::validation::InvalidInput;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

pub const MAX_PROPOSALS_PER_RUN: i64 = 10;

use crate::config::filesystems::VAULT_DISK;
use crate::config::services::MicrosoftConnector;
use crate::models::agent_runtime::{
    PROPOSAL_KIND_CREATE_APPOINTMENT, PROPOSAL_KIND_CREATE_TASK, PROPOSAL_KIND_IMPORT_EXTERNAL_FILE,
    PROPOSAL_KIND_LOG_TIME_ENTRY, PROPOSAL_KIND_PROPOSE_MEMORY, PROPOSAL_KIND_REGISTER_INTERACTION,
    PROPOSAL_KIND_SAVE_VAULT_DRAFT, PROPOSAL_STATUS_APPROVED, PROPOSAL_STATUS_PENDING, PROPOSAL_STATUS_REJECTED,
    RUN_STATUS_RUNNING,
};
use crate::models::connector::{AUDIT_EVENT_IMPORT, ConnectorAuditLog, ConnectorPolicy, PROVIDER_MICROSOFT_365};
use crate::models::firm_memory::{SCOPE_FIRM, SCOPE_PERSONAL, STATUS_APPROVED};
use crate::models::rag_chunk::{SOURCE_FIRM_MEMORY, SOURCE_VAULT_DOCUMENT};
use crate::models::task::{AGENDA_AREAS, TASK_PRIORITIES, can_view_linked_case};
use crate::models::{
    AgentProposal, AgentProposalPolicy, Contact, ContactPolicy, Firm, FirmMemory, FirmMemoryPolicy, Task, TaskPolicy,
    User, VaultDocumentPolicy, record_activity,
};
use crate::services::connectors::microsoft::MicrosoftGraphConnector;
use crate::services::connectors::{
    ConnectorError, ConnectorTransport, DocumentConnector, NoNetworkConnectorTransport, ReqwestConnectorTransport,
    effective_microsoft_enabled, oauth,
};
use crate::services::rag::jobs::IndexRagSource;
use crate::services::vault::{self, DOCUMENT_KINDS, ExternalSource, MAX_DOCUMENT_BYTES, NewDocument};
use crate::support::lenient_encrypted::from_outside;

use super::case_context::{CaseAccess, can_view_cases, resolve_case};

mod appointments;
mod interactions;
mod memory_import;
mod tasks_vault;
mod time_entries;

pub use appointments::CreateAppointmentProposalPayload;
pub use interactions::RegisterInteractionProposalPayload;
pub use time_entries::LogTimeEntryProposalPayload;

use appointments::approve_create_appointment;
use interactions::approve_register_interaction;
use memory_import::*;
use tasks_vault::*;
use time_entries::approve_log_time_entry;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CreateTaskProposalPayload {
    /// `None` for a reminder of the person, outside any case.
    pub legal_case_id: Option<i64>,
    pub title: String,
    pub description: Option<String>,
    pub priority: String,
    pub due_on: Option<String>,
    /// One of [`AGENDA_AREAS`]. Missing on proposals recorded before #393, which are all about cases (`law`).
    #[serde(default)]
    pub area: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SaveVaultDraftProposalPayload {
    pub legal_case_id: i64,
    pub title: String,
    pub kind: String,
    pub content: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProposeMemoryProposalPayload {
    pub title: String,
    pub content: String,
    pub scope: String,
    pub legal_case_id: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImportExternalFileProposalPayload {
    pub drive_id: String,
    pub item_id: String,
    pub title: String,
    pub kind: String,
    pub legal_case_id: Option<i64>,
    pub contact_id: Option<i64>,
}

pub enum ProposalDecisionOutcome {
    Approved { record_type: String, record_id: i64 },
    Rejected,
}

/// Identity of a proposal being approved, shared by the `approve_*` executors.
struct Approval<'a> {
    firm_id: i64,
    proposal_id: i64,
    user_id: i64,
    now: laravel::time::Timestamp,
    run_id: i64,
    agent_type: &'a str,
}

fn approval_for<'a>(user: &User, firm_id: i64, proposal: &'a AgentProposal) -> Approval<'a> {
    Approval {
        firm_id,
        proposal_id: proposal.id,
        user_id: user.id,
        now: laravel::now().timestamp(),
        run_id: proposal.run_id,
        agent_type: proposal.agent_type.as_str(),
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn record_proposal(
    firm_id: i64,
    session_id: i64,
    run_id: i64,
    subtask_id: i64,
    legal_case_id: Option<i64>,
    agent_type: &str,
    kind: &str,
    title: &str,
    payload_json: &str,
) -> laravel::Result<AgentProposal> {
    let payload_hash = hex::encode(Sha256::digest(payload_json.as_bytes()));
    let now = laravel::now().timestamp();

    Box::pin(db::transaction(async |tx| {
        lock_run(tx, firm_id, run_id).await?;
        if let Some(existing) = find_duplicate_proposal(firm_id, run_id, kind, &payload_hash).await? {
            return Ok(existing);
        }
        ensure_proposal_capacity(tx, firm_id, run_id).await?;

        create!(AgentProposal {
            firm_id,
            session_id,
            run_id,
            subtask_id,
            legal_case_id,
            agent_type: agent_type.to_string(),
            kind: kind.to_string(),
            status: PROPOSAL_STATUS_PENDING.to_string(),
            title_encrypted: from_outside(title.to_string()),
            payload_encrypted: payload_json.to_string(),
            payload_hash: Some(payload_hash),
            created_at: now,
            updated_at: now,
        })
        .await
    }))
    .await
}

/// Locks the run, or answers 409 when it was stopped, timed out, revoked or erased while the tool worked (ADR 0083).
async fn lock_run(tx: &mut laravel::db::Transaction<'_>, firm_id: i64, run_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM agent_runs WHERE firm_id = $1 AND id = $2 AND status = $3 FOR UPDATE")
        .bind(firm_id)
        .bind(run_id)
        .bind(RUN_STATUS_RUNNING)
        .select_one_as::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(409))?;
    Ok(())
}

async fn find_duplicate_proposal(
    firm_id: i64,
    run_id: i64,
    kind: &str,
    payload_hash: &str,
) -> laravel::Result<Option<AgentProposal>> {
    AgentProposal::query()
        .filter(
            AgentProposal::firm_id.eq(firm_id)
                & AgentProposal::run_id.eq(run_id)
                & AgentProposal::kind.eq(kind)
                & AgentProposal::payload_hash.eq(Some(payload_hash.to_string())),
        )
        .first()
        .await
}

async fn ensure_proposal_capacity(
    tx: &mut laravel::db::Transaction<'_>,
    firm_id: i64,
    run_id: i64,
) -> laravel::Result<()> {
    let existing_count: i64 = tx
        .query("SELECT COUNT(*) FROM agent_proposals WHERE firm_id = $1 AND run_id = $2")
        .bind(firm_id)
        .bind(run_id)
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    if existing_count >= MAX_PROPOSALS_PER_RUN {
        return Err(invalid_proposal("Limite de propostas por execução atingido."));
    }
    Ok(())
}

pub async fn approve_proposal(user: &User, firm_id: i64, proposal_id: i64) -> laravel::Result<ProposalDecisionOutcome> {
    approve_proposal_with_connector(user, firm_id, proposal_id, None).await
}

pub async fn approve_proposal_with_connector(
    user: &User,
    firm_id: i64,
    proposal_id: i64,
    connector_transport: Option<Arc<dyn ConnectorTransport>>,
) -> laravel::Result<ProposalDecisionOutcome> {
    let proposal = find_authorized_proposal(user, firm_id, proposal_id).await?;
    if proposal.status != PROPOSAL_STATUS_PENDING {
        return Err(laravel::abort(409));
    }

    match proposal.kind.as_str() {
        PROPOSAL_KIND_CREATE_TASK => Box::pin(approve_create_task(user, firm_id, &proposal)).await,
        PROPOSAL_KIND_CREATE_APPOINTMENT => Box::pin(approve_create_appointment(user, firm_id, &proposal)).await,
        PROPOSAL_KIND_REGISTER_INTERACTION => Box::pin(approve_register_interaction(user, firm_id, &proposal)).await,
        PROPOSAL_KIND_LOG_TIME_ENTRY => Box::pin(approve_log_time_entry(user, firm_id, &proposal)).await,
        PROPOSAL_KIND_SAVE_VAULT_DRAFT => Box::pin(approve_save_vault_draft(user, firm_id, &proposal)).await,
        PROPOSAL_KIND_PROPOSE_MEMORY => Box::pin(approve_propose_memory(user, firm_id, &proposal)).await,
        PROPOSAL_KIND_IMPORT_EXTERNAL_FILE => {
            Box::pin(approve_import_external_file(
                user,
                firm_id,
                &proposal,
                connector_transport,
            ))
            .await
        }
        _ => Err(laravel::abort(400)),
    }
}

pub async fn reject_proposal(user: &User, firm_id: i64, proposal_id: i64) -> laravel::Result<ProposalDecisionOutcome> {
    let proposal = find_authorized_proposal(user, firm_id, proposal_id).await?;
    let now = laravel::now().timestamp();
    let user_id = user.id;
    db::transaction(async |tx| {
        if !lock_pending_proposal(tx, firm_id, proposal.id).await? {
            return Err(laravel::abort(409));
        }
        mark_proposal_rejected(tx, firm_id, user_id, now, &proposal).await?;
        Ok(ProposalDecisionOutcome::Rejected)
    })
    .await
}

async fn find_authorized_proposal(user: &User, firm_id: i64, proposal_id: i64) -> laravel::Result<AgentProposal> {
    let proposal = AgentProposal::query()
        .filter(AgentProposal::firm_id.eq(firm_id) & AgentProposal::id.eq(proposal_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    user.authorize(AgentProposalPolicy::decide, &proposal).await?;
    Ok(proposal)
}

async fn mark_proposal_rejected(
    tx: &mut laravel::db::Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    now: laravel::time::Timestamp,
    proposal: &AgentProposal,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE agent_proposals
         SET status = $1, decided_by_id = $2, decided_at = $3, updated_at = $3
         WHERE firm_id = $4 AND id = $5",
    )
    .bind(PROPOSAL_STATUS_REJECTED)
    .bind(user_id)
    .bind(now)
    .bind(firm_id)
    .bind(proposal.id)
    .update()
    .await?;

    record_activity(
        Some(firm_id),
        Some(user_id),
        "agent_proposal.rejected",
        Some("AgentProposal"),
        Some(proposal.id),
        json!({
            "run_id": proposal.run_id,
            "kind": proposal.kind,
            "agent_type": proposal.agent_type,
        }),
    )
    .await?;
    Ok(())
}

async fn ensure_open_case(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<()> {
    match resolve_case(user, firm_id, case_id).await? {
        CaseAccess::Open(_) => Ok(()),
        CaseAccess::Sealed { .. } => Err(invalid_proposal(
            "Propostas vinculadas a processos em segredo de justiça não podem ser executadas.",
        )),
        CaseAccess::NotFound => Err(laravel::abort(404)),
    }
}

/// The contact must be one `user` may see and must not be erased; otherwise 404, as if it did not exist.
async fn ensure_active_contact(user: &User, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    if !ContactPolicy::view_any(user, firm_id).await {
        return Err(laravel::abort(404));
    }
    let active = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(contact_id) & Contact::anonymized_at.is_null())
        .exists()
        .await?;
    if active { Ok(()) } else { Err(laravel::abort(404)) }
}

const UNREADABLE_PROPOSAL: &str =
    "O conteúdo guardado desta proposta está ilegível, e nada foi registrado. Recuse a proposta e peça de novo.";

/// The payload as its executor reads it. An erased one no longer parses and is refused (422).
fn parse_payload<T: serde::de::DeserializeOwned>(proposal: &AgentProposal) -> laravel::Result<T> {
    let payload = proposal
        .payload_encrypted
        .read("agent_proposals", proposal.id)
        .map_err(|_| laravel::abort_with(422, UNREADABLE_PROPOSAL))?;
    serde_json::from_str(payload.map(String::as_str).unwrap_or_default()).map_err(|_| laravel::abort(422))
}

/// Creates the record and marks the proposal approved in one transaction. A proposal that was decided in the meantime
/// answers 409 before `create` runs. `names` are the proposal kind and the stored record type.
async fn commit_approval(
    tx: &mut laravel::db::Transaction<'_>,
    approval: &Approval<'_>,
    names: (&str, &str),
    create: impl Future<Output = laravel::Result<i64>> + Send,
) -> laravel::Result<ProposalDecisionOutcome> {
    if !lock_pending_proposal(tx, approval.firm_id, approval.proposal_id).await? {
        return Err(laravel::abort(409));
    }
    let (kind, record_type) = names;
    let record_id = create.await?;
    mark_proposal_approved(tx, approval, kind, record_type, record_id).await?;
    Ok(ProposalDecisionOutcome::Approved {
        record_type: record_type.to_string(),
        record_id,
    })
}

async fn lock_pending_proposal(
    tx: &mut laravel::db::Transaction<'_>,
    firm_id: i64,
    proposal_id: i64,
) -> laravel::Result<bool> {
    let status = tx
        .query("SELECT status FROM agent_proposals WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(proposal_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(status == PROPOSAL_STATUS_PENDING)
}

async fn mark_proposal_approved(
    tx: &mut laravel::db::Transaction<'_>,
    approval: &Approval<'_>,
    kind: &str,
    record_type: &str,
    record_id: i64,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE agent_proposals
         SET status = $1, decided_by_id = $2, decided_at = $3,
             executed_record_type = $4, executed_record_id = $5, updated_at = $3
         WHERE firm_id = $6 AND id = $7",
    )
    .bind(PROPOSAL_STATUS_APPROVED)
    .bind(approval.user_id)
    .bind(approval.now)
    .bind(record_type)
    .bind(record_id)
    .bind(approval.firm_id)
    .bind(approval.proposal_id)
    .update()
    .await?;

    record_activity(
        Some(approval.firm_id),
        Some(approval.user_id),
        "agent_proposal.approved",
        Some("AgentProposal"),
        Some(approval.proposal_id),
        json!({
            "run_id": approval.run_id,
            "kind": kind,
            "agent_type": approval.agent_type,
            "executed_record_type": record_type,
            "executed_record_id": record_id,
        }),
    )
    .await?;
    Ok(())
}

/// Removes a staged vault file after a failed or superseded approval.
async fn discard_vault_file(path: &str) -> laravel::Result<()> {
    let _ = storage::disk(VAULT_DISK)?.delete(path).await;
    Ok(())
}

async fn dispatch_index(firm_id: i64, source_type: &str, source_id: i64) {
    let _ = queue::dispatch(IndexRagSource {
        firm_id,
        source_type: source_type.to_string(),
        source_id,
    })
    .await;
}

fn document_kind(kind: &str) -> &str {
    if DOCUMENT_KINDS.contains(&kind) { kind } else { "other" }
}

fn invalid_proposal(message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add("proposal", message);
    errors.into()
}

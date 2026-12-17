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
use crate::jobs::IndexRagSource;
use crate::models::agent_runtime::{
    PROPOSAL_KIND_CREATE_TASK, PROPOSAL_KIND_IMPORT_EXTERNAL_FILE, PROPOSAL_KIND_PROPOSE_MEMORY,
    PROPOSAL_KIND_SAVE_VAULT_DRAFT, PROPOSAL_STATUS_APPROVED, PROPOSAL_STATUS_PENDING, PROPOSAL_STATUS_REJECTED,
};
use crate::models::connector::{AUDIT_EVENT_IMPORT, ConnectorAuditLog, ConnectorPolicy, PROVIDER_MICROSOFT_365};
use crate::models::firm_memory::{SCOPE_FIRM, SCOPE_PERSONAL, STATUS_APPROVED};
use crate::models::rag_chunk::{SOURCE_FIRM_MEMORY, SOURCE_VAULT_DOCUMENT};
use crate::models::task::{TASK_PRIORITIES, can_view_linked_case};
use crate::models::{
    AgentProposal, AgentProposalPolicy, Contact, ContactPolicy, Firm, FirmMemory, FirmMemoryPolicy, Task, TaskPolicy,
    User, VaultDocumentPolicy, record_activity,
};
use crate::services::connectors::microsoft::MicrosoftGraphConnector;
use crate::services::connectors::{
    ConnectorError, ConnectorTransport, DocumentConnector, NoNetworkConnectorTransport, ReqwestConnectorTransport,
    effective_microsoft_enabled, oauth,
};
use crate::services::vault::{self, DOCUMENT_KINDS, ExternalSource, MAX_DOCUMENT_BYTES, NewDocument};

use super::case_context::{CaseAccess, can_view_cases, resolve_case};

mod memory_import;
mod tasks_vault;

use memory_import::*;
use tasks_vault::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CreateTaskProposalPayload {
    pub legal_case_id: i64,
    pub title: String,
    pub description: Option<String>,
    pub priority: String,
    pub due_on: Option<String>,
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
    let kind_owned = kind.to_string();
    let agent_type_owned = agent_type.to_string();
    let title_owned = title.to_string();
    let payload_owned = payload_json.to_string();

    Box::pin(db::transaction(async |tx| {
        tx.query("SELECT id FROM agent_runs WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(run_id)
            .select_one_as::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;

        if let Some(existing) = AgentProposal::query()
            .filter(
                AgentProposal::firm_id.eq(firm_id)
                    & AgentProposal::run_id.eq(run_id)
                    & AgentProposal::kind.eq(&kind_owned)
                    & AgentProposal::payload_hash.eq(Some(payload_hash.clone())),
            )
            .first()
            .await?
        {
            return Ok(existing);
        }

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

        create!(AgentProposal {
            firm_id,
            session_id,
            run_id,
            subtask_id,
            legal_case_id,
            agent_type: agent_type_owned,
            kind: kind_owned,
            status: PROPOSAL_STATUS_PENDING.to_string(),
            title_encrypted: title_owned,
            payload_encrypted: payload_owned,
            payload_hash: Some(payload_hash),
            created_at: now,
            updated_at: now,
        })
        .await
    }))
    .await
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
    let proposal = AgentProposal::query()
        .filter(AgentProposal::firm_id.eq(firm_id) & AgentProposal::id.eq(proposal_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    user.authorize(AgentProposalPolicy::decide, &proposal).await?;

    if proposal.status != PROPOSAL_STATUS_PENDING {
        return Err(laravel::abort(409));
    }

    match proposal.kind.as_str() {
        PROPOSAL_KIND_CREATE_TASK => Box::pin(approve_create_task(user, firm_id, &proposal)).await,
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
    let proposal = AgentProposal::query()
        .filter(AgentProposal::firm_id.eq(firm_id) & AgentProposal::id.eq(proposal_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    user.authorize(AgentProposalPolicy::decide, &proposal).await?;

    let now = laravel::now().timestamp();
    let user_id = user.id;
    let outcome = db::transaction(async |tx| {
        let locked = lock_pending_proposal(tx, firm_id, proposal.id).await?;
        if !locked {
            return Err(laravel::abort(409));
        }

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

        Ok(ProposalDecisionOutcome::Rejected)
    })
    .await?;

    Ok(outcome)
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

#[allow(clippy::too_many_arguments)]
async fn mark_proposal_approved(
    tx: &mut laravel::db::Transaction<'_>,
    firm_id: i64,
    proposal_id: i64,
    user_id: i64,
    now: laravel::time::Timestamp,
    record_type: &str,
    record_id: i64,
    run_id: i64,
    kind: &str,
    agent_type: &str,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE agent_proposals
         SET status = $1, decided_by_id = $2, decided_at = $3,
             executed_record_type = $4, executed_record_id = $5, updated_at = $3
         WHERE firm_id = $6 AND id = $7",
    )
    .bind(PROPOSAL_STATUS_APPROVED)
    .bind(user_id)
    .bind(now)
    .bind(record_type)
    .bind(record_id)
    .bind(firm_id)
    .bind(proposal_id)
    .update()
    .await?;

    record_activity(
        Some(firm_id),
        Some(user_id),
        "agent_proposal.approved",
        Some("AgentProposal"),
        Some(proposal_id),
        json!({
            "run_id": run_id,
            "kind": kind,
            "agent_type": agent_type,
            "executed_record_type": record_type,
            "executed_record_id": record_id,
        }),
    )
    .await?;

    Ok(())
}

fn invalid_proposal(message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add("proposal", message);
    errors.into()
}

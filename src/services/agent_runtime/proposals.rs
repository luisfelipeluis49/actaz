//! Proposed actions for ERP agents (#53, ADR 0050).
//!
//! Agents never execute mutations directly. Proposal tools record encrypted `AgentProposal`
//! rows (`status = 'pending'`). Approving a proposal executes the underlying ERP action as the
//! approving user inside a single database transaction, enforcing the target model's policy,
//! sealed-case rules, idempotency (`FOR UPDATE` + `status = 'pending'`), and audit logging.

use laravel::auth::Authorizable;
use laravel::crypt;
use laravel::db;
use laravel::model::create;
use laravel::queue;
use laravel::storage;
use laravel::time::civil;
use laravel::validation::InvalidInput;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::config::filesystems::VAULT_DISK;
use crate::jobs::IndexRagSource;
use crate::models::agent_runtime::{
    PROPOSAL_KIND_CREATE_TASK, PROPOSAL_KIND_PROPOSE_MEMORY, PROPOSAL_KIND_SAVE_VAULT_DRAFT, PROPOSAL_STATUS_APPROVED,
    PROPOSAL_STATUS_PENDING, PROPOSAL_STATUS_REJECTED,
};
use crate::models::firm_memory::{SCOPE_FIRM, SCOPE_PERSONAL, STATUS_APPROVED};
use crate::models::rag_chunk::{SOURCE_FIRM_MEMORY, SOURCE_VAULT_DOCUMENT};
use crate::models::task::{TASK_PRIORITIES, can_view_linked_case};
use crate::models::{
    AgentProposal, FirmMemory, FirmMemoryPolicy, Task, TaskPolicy, User, VaultDocumentPolicy, record_activity,
};
use crate::services::vault::{self, DOCUMENT_KINDS, NewDocument};

use super::case_context::{CaseAccess, can_view_cases, resolve_case};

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
    let now = laravel::now().timestamp();
    create!(AgentProposal {
        firm_id,
        session_id,
        run_id,
        subtask_id,
        legal_case_id,
        agent_type: agent_type.to_string(),
        kind: kind.to_string(),
        status: PROPOSAL_STATUS_PENDING.to_string(),
        title_encrypted: title.to_string(),
        payload_encrypted: payload_json.to_string(),
        created_at: now,
        updated_at: now,
    })
    .await
}

pub async fn approve_proposal(user: &User, firm_id: i64, proposal_id: i64) -> laravel::Result<ProposalDecisionOutcome> {
    let proposal = AgentProposal::query()
        .filter(AgentProposal::firm_id.eq(firm_id) & AgentProposal::id.eq(proposal_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    if proposal.status != PROPOSAL_STATUS_PENDING {
        return Err(laravel::abort(409));
    }

    match proposal.kind.as_str() {
        PROPOSAL_KIND_CREATE_TASK => Box::pin(approve_create_task(user, firm_id, &proposal)).await,
        PROPOSAL_KIND_SAVE_VAULT_DRAFT => Box::pin(approve_save_vault_draft(user, firm_id, &proposal)).await,
        PROPOSAL_KIND_PROPOSE_MEMORY => Box::pin(approve_propose_memory(user, firm_id, &proposal)).await,
        _ => Err(laravel::abort(400)),
    }
}

pub async fn reject_proposal(user: &User, firm_id: i64, proposal_id: i64) -> laravel::Result<ProposalDecisionOutcome> {
    let proposal = AgentProposal::query()
        .filter(AgentProposal::firm_id.eq(firm_id) & AgentProposal::id.eq(proposal_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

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

async fn approve_create_task(
    user: &User,
    firm_id: i64,
    proposal: &AgentProposal,
) -> laravel::Result<ProposalDecisionOutcome> {
    user.authorize(TaskPolicy::create, firm_id).await?;

    let payload: CreateTaskProposalPayload =
        serde_json::from_str(proposal.payload_encrypted.as_str()).map_err(|_| laravel::abort(422))?;

    if !can_view_linked_case(user.id, firm_id, Some(payload.legal_case_id)).await {
        return Err(laravel::abort(403));
    }
    ensure_open_case(user, firm_id, payload.legal_case_id).await?;

    let priority = if TASK_PRIORITIES.contains(&payload.priority.as_str()) {
        payload.priority.clone()
    } else {
        "normal".to_string()
    };
    let due_on = payload
        .due_on
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::parse::<civil::Date>)
        .transpose()
        .map_err(|_| invalid_proposal("Data de vencimento da tarefa inválida."))?;

    let title = payload.title.trim().to_string();
    if title.is_empty() || title.len() > 255 {
        return Err(invalid_proposal("Título da tarefa inválido."));
    }
    let description = payload
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let now = laravel::now().timestamp();
    let user_id = user.id;
    let proposal_id = proposal.id;
    let run_id = proposal.run_id;
    let agent_type = proposal.agent_type.clone();

    db::transaction(async |tx| {
        if !lock_pending_proposal(tx, firm_id, proposal_id).await? {
            return Err(laravel::abort(409));
        }

        let task = create!(Task {
            firm_id: firm_id,
            legal_case_id: Some(payload.legal_case_id),
            assignee_id: Some(user_id),
            area: "law".to_string(),
            title: title,
            description: description,
            status: "todo".to_string(),
            due_on: due_on,
            priority: priority,
            created_by_id: Some(user_id),
        })
        .await?;

        record_activity(
            Some(firm_id),
            Some(user_id),
            "task.created",
            Some("Task"),
            Some(task.id),
            json!({
                "area": task.area,
                "status": task.status,
                "priority": task.priority,
                "assignee_id": task.assignee_id,
                "legal_case_id": task.legal_case_id,
                "due_on": task.due_on,
                "from_agent_proposal_id": proposal_id,
            }),
        )
        .await?;

        mark_proposal_approved(
            tx,
            firm_id,
            proposal_id,
            user_id,
            now,
            "Task",
            task.id,
            run_id,
            "create_task",
            &agent_type,
        )
        .await?;

        Ok(ProposalDecisionOutcome::Approved {
            record_type: "Task".to_string(),
            record_id: task.id,
        })
    })
    .await
}

async fn approve_save_vault_draft(
    user: &User,
    firm_id: i64,
    proposal: &AgentProposal,
) -> laravel::Result<ProposalDecisionOutcome> {
    user.authorize(VaultDocumentPolicy::upload, &firm_id).await?;
    if !can_view_cases(user, firm_id).await {
        return Err(laravel::abort(403));
    }

    let payload: SaveVaultDraftProposalPayload =
        serde_json::from_str(proposal.payload_encrypted.as_str()).map_err(|_| laravel::abort(422))?;

    ensure_open_case(user, firm_id, payload.legal_case_id).await?;

    let kind = if DOCUMENT_KINDS.contains(&payload.kind.as_str()) {
        payload.kind.as_str()
    } else {
        "other"
    };

    let doc_id = vault::reserve_document_id().await?;
    let prepared = vault::prepare_text_document(firm_id, doc_id, &payload.title, &payload.content).await?;
    let storage_path = prepared.storage_path.clone();

    let now = laravel::now().timestamp();
    let user_id = user.id;
    let proposal_id = proposal.id;
    let run_id = proposal.run_id;
    let agent_type = proposal.agent_type.clone();

    let result = db::transaction(async |tx| {
        if !lock_pending_proposal(tx, firm_id, proposal_id).await? {
            return Err(laravel::abort(409));
        }

        let inserted_id = vault::insert_prepared(
            tx,
            &prepared,
            &NewDocument {
                title: &payload.title,
                kind,
                legal_case_id: Some(payload.legal_case_id),
                contact_id: None,
                uploaded_by_id: Some(user_id),
                retention_obligation: false,
                source_filing_proof_id: None,
                record_upload: true,
            },
            None,
        )
        .await?;

        record_activity(
            Some(firm_id),
            Some(user_id),
            "vault_document.created",
            Some("VaultDocument"),
            Some(inserted_id),
            json!({
                "kind": kind,
                "legal_case_id": payload.legal_case_id,
                "mime_type": "text/plain",
                "from_agent_proposal_id": proposal_id,
            }),
        )
        .await?;

        mark_proposal_approved(
            tx,
            firm_id,
            proposal_id,
            user_id,
            now,
            "VaultDocument",
            inserted_id,
            run_id,
            "save_vault_draft",
            &agent_type,
        )
        .await?;

        Ok(inserted_id)
    })
    .await;

    let inserted_id = match result {
        Ok(id) => id,
        Err(err) => {
            let _ = storage::disk(VAULT_DISK)?.delete(&storage_path).await;
            return Err(err);
        }
    };

    let _ = queue::dispatch(IndexRagSource {
        firm_id,
        source_type: SOURCE_VAULT_DOCUMENT.to_string(),
        source_id: inserted_id,
    })
    .await;

    Ok(ProposalDecisionOutcome::Approved {
        record_type: "VaultDocument".to_string(),
        record_id: inserted_id,
    })
}

async fn approve_propose_memory(
    user: &User,
    firm_id: i64,
    proposal: &AgentProposal,
) -> laravel::Result<ProposalDecisionOutcome> {
    let payload: ProposeMemoryProposalPayload =
        serde_json::from_str(proposal.payload_encrypted.as_str()).map_err(|_| laravel::abort(422))?;

    if let Some(case_id) = payload.legal_case_id {
        ensure_open_case(user, firm_id, case_id).await?;
    }

    let scope = match payload.scope.as_str() {
        SCOPE_PERSONAL => SCOPE_PERSONAL,
        _ => SCOPE_FIRM,
    };
    let title = payload.title.trim().to_string();
    let content = payload.content.trim().to_string();
    if title.is_empty() || title.len() > 160 || content.is_empty() || content.len() > 4000 {
        return Err(invalid_proposal("Título ou conteúdo da memória inválido."));
    }

    user.authorize(FirmMemoryPolicy::create, &firm_id).await?;
    let encrypted = crypt::encrypt_string(&content)?;
    let now = laravel::now().timestamp();
    let user_id = user.id;
    let proposal_id = proposal.id;
    let run_id = proposal.run_id;
    let agent_type = proposal.agent_type.clone();

    let memory_id = db::transaction(async |tx| {
        if !lock_pending_proposal(tx, firm_id, proposal_id).await? {
            return Err(laravel::abort(409));
        }

        let memory = create!(FirmMemory {
            firm_id: firm_id,
            user_id: Some(user_id),
            scope: scope.to_string(),
            status: STATUS_APPROVED.to_string(),
            title: title,
            content_encrypted: encrypted,
            proposed_by_agent: Some(agent_type.clone()),
            approved_by_id: Some(user_id),
            approved_at: Some(now),
            created_at: now,
            updated_at: now,
        })
        .await?;
        user.authorize(FirmMemoryPolicy::approve, &memory).await?;

        record_activity(
            Some(firm_id),
            Some(user_id),
            "firm_memory.approved",
            Some("FirmMemory"),
            Some(memory.id),
            json!({
                "scope": scope,
                "proposed_by_agent": agent_type,
                "from_agent_proposal_id": proposal_id,
            }),
        )
        .await?;

        mark_proposal_approved(
            tx,
            firm_id,
            proposal_id,
            user_id,
            now,
            "FirmMemory",
            memory.id,
            run_id,
            "propose_memory",
            &agent_type,
        )
        .await?;

        Ok(memory.id)
    })
    .await?;

    let _ = queue::dispatch(IndexRagSource {
        firm_id,
        source_type: SOURCE_FIRM_MEMORY.to_string(),
        source_id: memory_id,
    })
    .await;

    Ok(ProposalDecisionOutcome::Approved {
        record_type: "FirmMemory".to_string(),
        record_id: memory_id,
    })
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
    tx: &mut laravel::db::AnyTransaction<'_>,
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
    tx: &mut laravel::db::AnyTransaction<'_>,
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

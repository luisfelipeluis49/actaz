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

async fn approve_create_task(
    user: &User,
    firm_id: i64,
    proposal: &AgentProposal,
) -> laravel::Result<ProposalDecisionOutcome> {
    user.authorize(TaskPolicy::create, firm_id).await?;

    let payload: CreateTaskProposalPayload =
        serde_json::from_str(proposal.payload_encrypted.as_str()).map_err(|_| laravel::abort(422))?;

    if !can_view_linked_case(user.id, firm_id, Some(payload.legal_case_id)).await {
        return Err(laravel::abort(404));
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
    let now = laravel::now().timestamp();
    let user_id = user.id;
    let proposal_id = proposal.id;
    let run_id = proposal.run_id;
    let agent_type = proposal.agent_type.clone();
    let legal_case_id = payload.legal_case_id;

    let memory_id = db::transaction(async |tx| {
        if !lock_pending_proposal(tx, firm_id, proposal_id).await? {
            return Err(laravel::abort(409));
        }

        let memory = create!(FirmMemory {
            firm_id: firm_id,
            user_id: Some(user_id),
            legal_case_id: legal_case_id,
            scope: scope.to_string(),
            status: STATUS_APPROVED.to_string(),
            title_encrypted: title,
            content_encrypted: content,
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

async fn approve_import_external_file(
    user: &User,
    firm_id: i64,
    proposal: &AgentProposal,
    connector_transport: Option<Arc<dyn ConnectorTransport>>,
) -> laravel::Result<ProposalDecisionOutcome> {
    user.authorize(ConnectorPolicy::use_connectors, firm_id).await?;
    user.authorize(VaultDocumentPolicy::upload, &firm_id).await?;

    let config = laravel::config();
    let ms_config = config.section::<MicrosoftConnector>();
    let firm = Firm::find(firm_id).await?;
    if !effective_microsoft_enabled(ms_config, firm.as_ref()) {
        return Err(invalid_proposal(
            "Conector Microsoft 365 não configurado para este escritório.",
        ));
    }

    let payload: ImportExternalFileProposalPayload =
        serde_json::from_str(proposal.payload_encrypted.as_str()).map_err(|_| laravel::abort(422))?;

    if let Some(case_id) = payload.legal_case_id {
        ensure_open_case(user, firm_id, case_id).await?;
    }
    if let Some(contact_id) = payload.contact_id {
        if !ContactPolicy::view_any(user, firm_id).await {
            return Err(laravel::abort(404));
        }
        let exists = Contact::query()
            .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(contact_id))
            .exists()
            .await?;
        if !exists {
            return Err(laravel::abort(404));
        }
    }

    let kind = if DOCUMENT_KINDS.contains(&payload.kind.as_str()) {
        payload.kind.as_str()
    } else {
        "other"
    };

    let transport: Arc<dyn ConnectorTransport> = match connector_transport {
        Some(t) => t,
        None if config.app.env == laravel::config::app::Environment::Testing => Arc::new(NoNetworkConnectorTransport),
        None => Arc::new(ReqwestConnectorTransport),
    };

    let access_token = match oauth::get_valid_access_token(transport.as_ref(), ms_config, firm_id, user.id).await {
        Ok(token) => token,
        Err(ConnectorError::ReconnectRequired | ConnectorError::NotConfigured) => {
            return Err(invalid_proposal(
                "Microsoft 365 não conectado ou expirado para este usuário.",
            ));
        }
        Err(err) => return Err(invalid_proposal(&err.to_string())),
    };

    let connector = MicrosoftGraphConnector::new(transport);
    let item = match connector
        .get_item(&access_token, payload.drive_id.trim(), payload.item_id.trim())
        .await
    {
        Ok(item) => item,
        Err(ConnectorError::NotFound) => return Err(laravel::abort(404)),
        Err(err) => return Err(invalid_proposal(&err.to_string())),
    };
    if item.is_folder {
        return Err(invalid_proposal("Selecione um arquivo, não uma pasta."));
    }
    if let Some(size) = item.size_bytes
        && (size <= 0 || size as usize > MAX_DOCUMENT_BYTES)
    {
        return Err(invalid_proposal("O documento deve ter até 10 MB."));
    }

    let bytes = match connector
        .download_bytes(&access_token, &item.drive_id, &item.item_id, MAX_DOCUMENT_BYTES)
        .await
    {
        Ok(b) => b,
        Err(ConnectorError::TooLarge) => return Err(invalid_proposal("O documento deve ter até 10 MB.")),
        Err(ConnectorError::NotFound) => return Err(laravel::abort(404)),
        Err(err) => return Err(invalid_proposal(&err.to_string())),
    };

    let doc_id = vault::reserve_document_id().await?;
    let prepared = vault::prepare_document(firm_id, doc_id, &payload.title, bytes).await?;
    let storage_path = prepared.storage_path.clone();

    let now = laravel::now().timestamp();
    let user_id = user.id;
    let proposal_id = proposal.id;
    let run_id = proposal.run_id;
    let agent_type = proposal.agent_type.clone();

    let source = ExternalSource {
        connector: PROVIDER_MICROSOFT_365,
        drive_id: &item.drive_id,
        item_id: &item.item_id,
        etag: item.etag.as_deref(),
    };
    let doc_input = NewDocument {
        title: &payload.title,
        kind,
        legal_case_id: payload.legal_case_id,
        contact_id: payload.contact_id,
        uploaded_by_id: Some(user_id),
        retention_obligation: false,
        source_filing_proof_id: None,
        record_upload: true,
    };

    let result = db::transaction(async |tx| {
        if !lock_pending_proposal(tx, firm_id, proposal_id).await? {
            return Err(laravel::abort(409));
        }

        let (actual_id, created_new) =
            vault::insert_external_prepared(tx, firm_id, &prepared, &doc_input, &source).await?;

        mark_proposal_approved(
            tx,
            firm_id,
            proposal_id,
            user_id,
            now,
            "VaultDocument",
            actual_id,
            run_id,
            PROPOSAL_KIND_IMPORT_EXTERNAL_FILE,
            &agent_type,
        )
        .await?;

        Ok((actual_id, created_new))
    })
    .await;

    let (actual_id, created_new) = match result {
        Ok(res) => res,
        Err(err) => {
            let _ = storage::disk(VAULT_DISK)?.delete(&storage_path).await;
            return Err(err);
        }
    };
    if !created_new || actual_id != prepared.id {
        let _ = storage::disk(VAULT_DISK)?.delete(&storage_path).await;
    }

    if created_new {
        let _ = queue::dispatch(IndexRagSource {
            firm_id,
            source_type: SOURCE_VAULT_DOCUMENT.to_string(),
            source_id: actual_id,
        })
        .await;
        let _ = ConnectorAuditLog::record(
            firm_id,
            user.id,
            PROVIDER_MICROSOFT_365,
            AUDIT_EVENT_IMPORT,
            Some(item.drive_id),
            Some(item.item_id),
            item.etag,
            Some(actual_id),
        )
        .await;
    }

    Ok(ProposalDecisionOutcome::Approved {
        record_type: "VaultDocument".to_string(),
        record_id: actual_id,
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

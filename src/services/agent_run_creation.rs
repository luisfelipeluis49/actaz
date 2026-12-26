//! Storing what a user asks the assistant (#52, ADR 0048): a new conversation or the next request of one, each with its
//! queued run, attachments and message in one transaction.
//!
//! An erasure looks for the rows about its contact once. The contact is therefore held first (#393, ADR 0083): either
//! the erasure waits and finds the new rows, or it came first and the request is refused.

use laravel::db::{self, Transaction};
use laravel::model::{create, update};

use crate::models::agent_runtime::RUN_STATUS_QUEUED;
use crate::models::{AgentMessageRecord, AgentRun, AgentRunAttachment, AgentSession};
use crate::services::agent_routing::UserRoutingMode;
use crate::services::agent_runtime::{DEFAULT_TOKEN_BUDGET, LegalWorkflowSpec};
use crate::services::vault::{self, NewDocument, PreparedDocument};
use crate::services::{crm_funnel, crm_retention};
use crate::support::lenient_encrypted::from_outside;

const TITLE_CHARS: usize = 80;

/// Whose conversation starts, and what it is about. The caller has checked that the user may see both links.
#[derive(Clone, Copy, Debug)]
pub struct NewSession {
    pub firm_id: i64,
    pub user_id: i64,
    pub legal_case_id: Option<i64>,
    pub contact_id: Option<i64>,
}

/// A validated request, with its files already in storage.
pub struct NewRequest<'a> {
    pub prompt: String,
    pub routing_mode: UserRoutingMode,
    pub workflow: Option<&'static LegalWorkflowSpec>,
    pub files: &'a [PreparedDocument],
}

#[derive(Debug)]
pub struct CreatedRun {
    pub session_id: i64,
    pub run_id: i64,
    /// The vault documents of the files, which still have to be indexed.
    pub document_ids: Vec<i64>,
}

/// Starts a conversation with its first run.
pub async fn start_session(new: NewSession, request: NewRequest<'_>) -> laravel::Result<CreatedRun> {
    db::transaction(async |tx| {
        hold_contact(tx, new.firm_id, new.contact_id).await?;
        let session = create!(AgentSession {
            firm_id: new.firm_id,
            user_id: new.user_id,
            legal_case_id: new.legal_case_id,
            contact_id: new.contact_id,
            title_encrypted: from_outside(request.prompt.chars().take(TITLE_CHARS).collect()),
        })
        .await?;
        Box::pin(insert_run(tx, &session, request)).await
    })
    .await
}

/// Adds a run to the conversation, about the same case and contact.
pub async fn continue_session(session: &mut AgentSession, request: NewRequest<'_>) -> laravel::Result<CreatedRun> {
    db::transaction(async |tx| {
        hold_contact(tx, session.firm_id, session.contact_id).await?;
        ensure_same_contact(session).await?;
        let created = Box::pin(insert_run(tx, session, request)).await?;
        update!(session {
            updated_at: laravel::now().timestamp(),
        })
        .await?;
        Ok(created)
    })
    .await
}

async fn hold_contact(tx: &mut Transaction<'_>, firm_id: i64, contact_id: Option<i64>) -> laravel::Result<()> {
    match contact_id {
        Some(id) if !crm_retention::hold_contact(tx, firm_id, id).await? => Err(contact_gone()),
        _ => Ok(()),
    }
}

/// Refuses a conversation whose link was cut after it was loaded: a partial anonymization keeps the client's row. Only
/// a query of its own, once the contact is held, sees that.
async fn ensure_same_contact(session: &AgentSession) -> laravel::Result<()> {
    if session.contact_id.is_none() {
        return Ok(());
    }
    let same = AgentSession::query().filter(
        AgentSession::firm_id.eq(session.firm_id)
            & AgentSession::id.eq(session.id)
            & AgentSession::contact_id.eq(session.contact_id),
    );
    if same.exists().await? {
        return Ok(());
    }
    Err(contact_gone())
}

fn contact_gone() -> laravel::Error {
    crm_funnel::field_error("contact_id", "Este contato não está mais disponível.")
}

#[inline(never)]
async fn insert_run(
    tx: &mut Transaction<'_>,
    session: &AgentSession,
    request: NewRequest<'_>,
) -> laravel::Result<CreatedRun> {
    let run = create!(AgentRun {
        firm_id: session.firm_id,
        session_id: session.id,
        user_id: session.user_id,
        legal_case_id: session.legal_case_id,
        contact_id: session.contact_id,
        status: RUN_STATUS_QUEUED.to_string(),
        prompt_encrypted: request.prompt.clone(),
        routing_mode: request.routing_mode.as_str().to_string(),
        workflow_key: request.workflow.map(|spec| spec.key.to_string()),
        prompt_version: request.workflow.map(|spec| spec.prompt_version.to_string()),
        token_budget: DEFAULT_TOKEN_BUDGET as i64,
        tokens_used: 0,
    })
    .await?;
    let document_ids = Box::pin(insert_attachments(tx, &run, request.files)).await?;
    create!(AgentMessageRecord {
        firm_id: run.firm_id,
        session_id: run.session_id,
        run_id: run.id,
        subtask_id: None,
        role: "user".to_string(),
        content_encrypted: request.prompt,
        created_at: laravel::now().timestamp(),
    })
    .await?;
    Ok(CreatedRun {
        session_id: run.session_id,
        run_id: run.id,
        document_ids,
    })
}

/// Stores the files in the vault, linked to the case or, without one, to the contact, whose erasure then covers them.
#[inline(never)]
async fn insert_attachments(
    tx: &mut Transaction<'_>,
    run: &AgentRun,
    files: &[PreparedDocument],
) -> laravel::Result<Vec<i64>> {
    let document = NewDocument {
        title: "Anexo do Assistente",
        kind: "other",
        legal_case_id: run.legal_case_id,
        contact_id: run.contact_id.filter(|_| run.legal_case_id.is_none()),
        uploaded_by_id: Some(run.user_id),
        retention_obligation: false,
        source_filing_proof_id: None,
        record_upload: true,
    };
    let mut document_ids = Vec::with_capacity(files.len());
    for file in files {
        let document_id = vault::insert_prepared(tx, file, &document, None).await?;
        create!(AgentRunAttachment {
            firm_id: run.firm_id,
            session_id: run.session_id,
            run_id: run.id,
            vault_document_id: document_id,
            mime_type: file.mime_type.clone(),
            size_bytes: file.size_bytes,
        })
        .await?;
        document_ids.push(document_id);
    }
    Ok(document_ids)
}

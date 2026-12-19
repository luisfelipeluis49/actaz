use super::*;
use crate::services::vault::PreparedDocument;

pub(super) async fn approve_create_task(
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

    let fields = task_fields(&payload)?;
    let approval = approval_for(user, firm_id, proposal);

    db::transaction(async |tx| {
        if !lock_pending_proposal(tx, firm_id, approval.proposal_id).await? {
            return Err(laravel::abort(409));
        }

        let task = insert_task(&approval, payload.legal_case_id, fields).await?;
        record_task_created(&approval, &task).await?;
        mark_proposal_approved(tx, &approval, "create_task", "Task", task.id).await?;

        Ok(ProposalDecisionOutcome::Approved {
            record_type: "Task".to_string(),
            record_id: task.id,
        })
    })
    .await
}

struct TaskFields {
    priority: String,
    due_on: Option<civil::Date>,
    title: String,
    description: Option<String>,
}

fn task_fields(payload: &CreateTaskProposalPayload) -> laravel::Result<TaskFields> {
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

    Ok(TaskFields {
        priority,
        due_on,
        title,
        description,
    })
}

async fn insert_task(approval: &Approval<'_>, legal_case_id: i64, fields: TaskFields) -> laravel::Result<Task> {
    let TaskFields {
        priority,
        due_on,
        title,
        description,
    } = fields;
    create!(Task {
        firm_id: approval.firm_id,
        legal_case_id: Some(legal_case_id),
        assignee_id: Some(approval.user_id),
        area: "law".to_string(),
        title: title,
        description: description,
        status: "todo".to_string(),
        due_on: due_on,
        priority: priority,
        created_by_id: Some(approval.user_id),
    })
    .await
}

async fn record_task_created(approval: &Approval<'_>, task: &Task) -> laravel::Result<()> {
    record_activity(
        Some(approval.firm_id),
        Some(approval.user_id),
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
            "from_agent_proposal_id": approval.proposal_id,
        }),
    )
    .await?;
    Ok(())
}

pub(super) async fn approve_save_vault_draft(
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

    let prepared = prepare_text_draft(firm_id, &payload).await?;
    let approval = approval_for(user, firm_id, proposal);
    let inserted_id = match insert_vault_draft(&approval, &prepared, &payload).await {
        Ok(id) => id,
        Err(err) => {
            discard_vault_file(&prepared.storage_path).await?;
            return Err(err);
        }
    };

    dispatch_index(firm_id, SOURCE_VAULT_DOCUMENT, inserted_id).await;

    Ok(ProposalDecisionOutcome::Approved {
        record_type: "VaultDocument".to_string(),
        record_id: inserted_id,
    })
}

async fn prepare_text_draft(
    firm_id: i64,
    payload: &SaveVaultDraftProposalPayload,
) -> laravel::Result<PreparedDocument> {
    let doc_id = vault::reserve_document_id().await?;
    vault::prepare_text_document(firm_id, doc_id, &payload.title, &payload.content).await
}

async fn insert_vault_draft(
    approval: &Approval<'_>,
    prepared: &PreparedDocument,
    payload: &SaveVaultDraftProposalPayload,
) -> laravel::Result<i64> {
    let kind = document_kind(&payload.kind);
    let doc_input = NewDocument {
        title: &payload.title,
        kind,
        legal_case_id: Some(payload.legal_case_id),
        contact_id: None,
        uploaded_by_id: Some(approval.user_id),
        retention_obligation: false,
        source_filing_proof_id: None,
        record_upload: true,
    };

    db::transaction(async |tx| {
        if !lock_pending_proposal(tx, approval.firm_id, approval.proposal_id).await? {
            return Err(laravel::abort(409));
        }

        let inserted_id = vault::insert_prepared(tx, prepared, &doc_input, None).await?;
        record_vault_draft_created(approval, kind, payload.legal_case_id, inserted_id).await?;
        mark_proposal_approved(tx, approval, "save_vault_draft", "VaultDocument", inserted_id).await?;

        Ok(inserted_id)
    })
    .await
}

async fn record_vault_draft_created(
    approval: &Approval<'_>,
    kind: &str,
    legal_case_id: i64,
    document_id: i64,
) -> laravel::Result<()> {
    record_activity(
        Some(approval.firm_id),
        Some(approval.user_id),
        "vault_document.created",
        Some("VaultDocument"),
        Some(document_id),
        json!({
            "kind": kind,
            "legal_case_id": legal_case_id,
            "mime_type": "text/plain",
            "from_agent_proposal_id": approval.proposal_id,
        }),
    )
    .await?;
    Ok(())
}

use super::*;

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

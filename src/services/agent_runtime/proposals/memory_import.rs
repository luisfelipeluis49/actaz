use super::*;

pub(super) async fn approve_propose_memory(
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

pub(super) async fn approve_import_external_file(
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

use super::*;
use crate::services::connectors::ExternalItem;
use crate::services::vault::PreparedDocument;

struct MemoryDraft {
    scope: &'static str,
    title: String,
    content: String,
    legal_case_id: Option<i64>,
}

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

    let draft = memory_draft(payload)?;
    user.authorize(FirmMemoryPolicy::create, &firm_id).await?;
    let approval = approval_for(user, firm_id, proposal);

    let memory_id = db::transaction(async |tx| {
        if !lock_pending_proposal(tx, firm_id, approval.proposal_id).await? {
            return Err(laravel::abort(409));
        }
        insert_approved_memory(tx, user, &approval, draft).await
    })
    .await?;

    dispatch_index(firm_id, SOURCE_FIRM_MEMORY, memory_id).await;

    Ok(ProposalDecisionOutcome::Approved {
        record_type: "FirmMemory".to_string(),
        record_id: memory_id,
    })
}

fn memory_draft(payload: ProposeMemoryProposalPayload) -> laravel::Result<MemoryDraft> {
    let scope = match payload.scope.as_str() {
        SCOPE_PERSONAL => SCOPE_PERSONAL,
        _ => SCOPE_FIRM,
    };
    let title = payload.title.trim().to_string();
    let content = payload.content.trim().to_string();
    if title.is_empty() || title.len() > 160 || content.is_empty() || content.len() > 4000 {
        return Err(invalid_proposal("Título ou conteúdo da memória inválido."));
    }
    Ok(MemoryDraft {
        scope,
        title,
        content,
        legal_case_id: payload.legal_case_id,
    })
}

async fn insert_approved_memory(
    tx: &mut laravel::db::Transaction<'_>,
    user: &User,
    approval: &Approval<'_>,
    draft: MemoryDraft,
) -> laravel::Result<i64> {
    let MemoryDraft {
        scope,
        title,
        content,
        legal_case_id,
    } = draft;
    let memory = create!(FirmMemory {
        firm_id: approval.firm_id,
        user_id: Some(approval.user_id),
        legal_case_id: legal_case_id,
        scope: scope.to_string(),
        status: STATUS_APPROVED.to_string(),
        title_encrypted: title,
        content_encrypted: content,
        proposed_by_agent: Some(approval.agent_type.to_string()),
        approved_by_id: Some(approval.user_id),
        approved_at: Some(approval.now),
        created_at: approval.now,
        updated_at: approval.now,
    })
    .await?;
    user.authorize(FirmMemoryPolicy::approve, &memory).await?;
    record_memory_approved(approval, scope, memory.id).await?;
    mark_proposal_approved(tx, approval, "propose_memory", "FirmMemory", memory.id).await?;
    Ok(memory.id)
}

async fn record_memory_approved(approval: &Approval<'_>, scope: &str, memory_id: i64) -> laravel::Result<()> {
    record_activity(
        Some(approval.firm_id),
        Some(approval.user_id),
        "firm_memory.approved",
        Some("FirmMemory"),
        Some(memory_id),
        json!({
            "scope": scope,
            "proposed_by_agent": approval.agent_type,
            "from_agent_proposal_id": approval.proposal_id,
        }),
    )
    .await?;
    Ok(())
}

/// A downloaded external file, staged in the vault store before the approval transaction.
struct StagedImport {
    prepared: PreparedDocument,
    item: ExternalItem,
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
    ensure_microsoft_enabled(ms_config, firm_id).await?;

    let payload = import_payload(proposal)?;
    ensure_import_links(user, firm_id, &payload).await?;

    let testing = config.app.env == laravel::config::app::Environment::Testing;
    let transport = import_transport(connector_transport, testing);
    let access_token = fetch_access_token(transport.as_ref(), ms_config, firm_id, user.id).await?;
    let connector = MicrosoftGraphConnector::new(transport);
    let item = fetch_import_item(&connector, &access_token, &payload).await?;
    let bytes = download_import_bytes(&connector, &access_token, &item).await?;

    let staged = stage_import(firm_id, &payload, item, bytes).await?;
    let approval = approval_for(user, firm_id, proposal);
    let (actual_id, created_new) = commit_import(&approval, &payload, &staged).await?;
    if created_new {
        record_import_side_effects(firm_id, user.id, actual_id, staged.item).await;
    }

    Ok(ProposalDecisionOutcome::Approved {
        record_type: "VaultDocument".to_string(),
        record_id: actual_id,
    })
}

fn import_payload(proposal: &AgentProposal) -> laravel::Result<ImportExternalFileProposalPayload> {
    serde_json::from_str(proposal.payload_encrypted.as_str()).map_err(|_| laravel::abort(422))
}

async fn ensure_microsoft_enabled(ms_config: &MicrosoftConnector, firm_id: i64) -> laravel::Result<()> {
    let firm = Firm::find(firm_id).await?;
    if effective_microsoft_enabled(ms_config, firm.as_ref()) {
        return Ok(());
    }
    Err(invalid_proposal(
        "Conector Microsoft 365 não configurado para este escritório.",
    ))
}

async fn ensure_import_links(
    user: &User,
    firm_id: i64,
    payload: &ImportExternalFileProposalPayload,
) -> laravel::Result<()> {
    if let Some(case_id) = payload.legal_case_id {
        ensure_open_case(user, firm_id, case_id).await?;
    }
    if let Some(contact_id) = payload.contact_id {
        ensure_contact_visible(user, firm_id, contact_id).await?;
    }
    Ok(())
}

async fn ensure_contact_visible(user: &User, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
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
    Ok(())
}

fn import_transport(given: Option<Arc<dyn ConnectorTransport>>, testing: bool) -> Arc<dyn ConnectorTransport> {
    match given {
        Some(transport) => transport,
        None if testing => Arc::new(NoNetworkConnectorTransport),
        None => Arc::new(ReqwestConnectorTransport),
    }
}

async fn fetch_access_token(
    transport: &dyn ConnectorTransport,
    ms_config: &MicrosoftConnector,
    firm_id: i64,
    user_id: i64,
) -> laravel::Result<String> {
    match oauth::get_valid_access_token(transport, ms_config, firm_id, user_id).await {
        Ok(token) => Ok(token),
        Err(ConnectorError::ReconnectRequired | ConnectorError::NotConfigured) => Err(invalid_proposal(
            "Microsoft 365 não conectado ou expirado para este usuário.",
        )),
        Err(err) => Err(invalid_proposal(&err.to_string())),
    }
}

async fn fetch_import_item(
    connector: &MicrosoftGraphConnector,
    access_token: &str,
    payload: &ImportExternalFileProposalPayload,
) -> laravel::Result<ExternalItem> {
    let item = match connector
        .get_item(access_token, payload.drive_id.trim(), payload.item_id.trim())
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
    Ok(item)
}

async fn download_import_bytes(
    connector: &MicrosoftGraphConnector,
    access_token: &str,
    item: &ExternalItem,
) -> laravel::Result<Vec<u8>> {
    match connector
        .download_bytes(access_token, &item.drive_id, &item.item_id, MAX_DOCUMENT_BYTES)
        .await
    {
        Ok(bytes) => Ok(bytes),
        Err(ConnectorError::TooLarge) => Err(invalid_proposal("O documento deve ter até 10 MB.")),
        Err(ConnectorError::NotFound) => Err(laravel::abort(404)),
        Err(err) => Err(invalid_proposal(&err.to_string())),
    }
}

async fn stage_import(
    firm_id: i64,
    payload: &ImportExternalFileProposalPayload,
    item: ExternalItem,
    bytes: Vec<u8>,
) -> laravel::Result<StagedImport> {
    let doc_id = vault::reserve_document_id().await?;
    let prepared = vault::prepare_document(firm_id, doc_id, &payload.title, bytes).await?;
    Ok(StagedImport { prepared, item })
}

/// Inserts the staged document and marks the proposal approved; returns `(document_id, created_new)`.
async fn commit_import(
    approval: &Approval<'_>,
    payload: &ImportExternalFileProposalPayload,
    staged: &StagedImport,
) -> laravel::Result<(i64, bool)> {
    let (actual_id, created_new) = match insert_import(approval, payload, staged).await {
        Ok(res) => res,
        Err(err) => {
            discard_vault_file(&staged.prepared.storage_path).await?;
            return Err(err);
        }
    };
    if !created_new || actual_id != staged.prepared.id {
        discard_vault_file(&staged.prepared.storage_path).await?;
    }
    Ok((actual_id, created_new))
}

async fn insert_import(
    approval: &Approval<'_>,
    payload: &ImportExternalFileProposalPayload,
    staged: &StagedImport,
) -> laravel::Result<(i64, bool)> {
    let source = ExternalSource {
        connector: PROVIDER_MICROSOFT_365,
        drive_id: &staged.item.drive_id,
        item_id: &staged.item.item_id,
        etag: staged.item.etag.as_deref(),
    };
    let doc_input = NewDocument {
        title: &payload.title,
        kind: document_kind(&payload.kind),
        legal_case_id: payload.legal_case_id,
        contact_id: payload.contact_id,
        uploaded_by_id: Some(approval.user_id),
        retention_obligation: false,
        source_filing_proof_id: None,
        record_upload: true,
    };

    db::transaction(async |tx| {
        if !lock_pending_proposal(tx, approval.firm_id, approval.proposal_id).await? {
            return Err(laravel::abort(409));
        }
        let (actual_id, created_new) =
            vault::insert_external_prepared(tx, approval.firm_id, &staged.prepared, &doc_input, &source).await?;
        mark_proposal_approved(
            tx,
            approval,
            PROPOSAL_KIND_IMPORT_EXTERNAL_FILE,
            "VaultDocument",
            actual_id,
        )
        .await?;
        Ok((actual_id, created_new))
    })
    .await
}

async fn record_import_side_effects(firm_id: i64, user_id: i64, document_id: i64, item: ExternalItem) {
    dispatch_index(firm_id, SOURCE_VAULT_DOCUMENT, document_id).await;
    let _ = ConnectorAuditLog::record(
        firm_id,
        user_id,
        PROVIDER_MICROSOFT_365,
        AUDIT_EVENT_IMPORT,
        Some(item.drive_id),
        Some(item.item_id),
        item.etag,
        Some(document_id),
    )
    .await;
}

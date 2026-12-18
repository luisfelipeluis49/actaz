use super::*;

#[derive(Serialize)]
struct AttachmentAudit {
    pub(super) vault_document_id: i64,
    pub(super) mime_type: String,
    pub(super) size_bytes: i64,
}

pub(super) struct LoadedAttachments {
    pub(super) parts: Vec<ContentPart>,
    pub(super) audit_json: Option<String>,
}

const PERSISTENCE_ERROR: &str = "persistence_error";

#[inline(never)]
pub(super) async fn load_run_attachments(user: &User, run: &AgentRun) -> Result<LoadedAttachments, String> {
    let rows = AgentRunAttachment::query()
        .filter(AgentRunAttachment::firm_id.eq(run.firm_id) & AgentRunAttachment::run_id.eq(run.id))
        .order_by(AgentRunAttachment::id.asc())
        .get()
        .await
        .map_err(|_| PERSISTENCE_ERROR.to_string())?;
    if rows.is_empty() {
        return Ok(LoadedAttachments {
            parts: Vec::new(),
            audit_json: None,
        });
    }
    if let Some(case_id) = run.legal_case_id {
        ensure_case_open(user, run.firm_id, case_id).await?;
    }

    let mut parts = Vec::with_capacity(rows.len());
    let mut audits = Vec::with_capacity(rows.len());
    let mut total_bytes = 0_usize;
    for row in rows {
        let doc = load_attachment_document(user, run, row.vault_document_id).await?;
        total_bytes = total_bytes.saturating_add(usize::try_from(doc.size_bytes).unwrap_or(usize::MAX));
        if total_bytes > MAX_INLINE_RAW_BYTES {
            return Err("attachment_limit_exceeded".to_string());
        }
        parts.push(attachment_part(user, &doc).await?);
        audits.push(AttachmentAudit {
            vault_document_id: doc.id,
            mime_type: doc.mime_type,
            size_bytes: doc.size_bytes,
        });
    }

    let audit_json = serde_json::to_string(&audits).ok();
    Ok(LoadedAttachments { parts, audit_json })
}

async fn ensure_case_open(user: &User, firm_id: i64, case_id: i64) -> Result<(), String> {
    match resolve_case(user, firm_id, case_id).await {
        Ok(CaseAccess::Open(_)) => Ok(()),
        Ok(CaseAccess::Sealed { .. } | CaseAccess::NotFound) => Err("sealed_attachment_blocked".to_string()),
        Err(_) => Err(PERSISTENCE_ERROR.to_string()),
    }
}

/// Loads a live vault document of the run's firm and checks the user may see its case.
async fn load_attachment_document(user: &User, run: &AgentRun, document_id: i64) -> Result<VaultDocument, String> {
    let doc = VaultDocument::query()
        .filter(
            VaultDocument::firm_id.eq(run.firm_id)
                & VaultDocument::id.eq(document_id)
                & VaultDocument::deleted_at.is_null()
                & VaultDocument::erased_at.is_null(),
        )
        .first()
        .await
        .map_err(|_| PERSISTENCE_ERROR.to_string())?
        .ok_or_else(|| "attachment_not_found".to_string())?;
    if let Some(case_id) = doc.legal_case_id {
        ensure_case_open(user, run.firm_id, case_id).await?;
    }
    Ok(doc)
}

async fn attachment_part(user: &User, doc: &VaultDocument) -> Result<ContentPart, String> {
    let bytes = vault::contents(doc).await.map_err(|_| PERSISTENCE_ERROR.to_string())?;
    let _ = vault::record_download(user.id, doc).await;
    content_part_for_bytes(&doc.mime_type, &bytes).ok_or_else(|| "unsupported_attachment".to_string())
}

pub(super) fn build_user_message(text: String, attachment_parts: &[ContentPart]) -> AgentMessage {
    if attachment_parts.is_empty() {
        AgentMessage::text(MessageRole::User, text)
    } else {
        let mut parts = Vec::with_capacity(attachment_parts.len() + 1);
        parts.push(ContentPart::Text { text: text.clone() });
        parts.extend(attachment_parts.iter().cloned());
        AgentMessage {
            role: MessageRole::User,
            content: text,
            parts,
        }
    }
}

use super::*;

#[derive(Serialize)]
pub(super) struct AttachmentAudit {
    pub(super) vault_document_id: i64,
    pub(super) mime_type: String,
    pub(super) size_bytes: i64,
}

pub(super) struct LoadedAttachments {
    pub(super) parts: Vec<ContentPart>,
    pub(super) audit_json: Option<String>,
}

#[inline(never)]
pub(super) async fn load_run_attachments(user: &User, run: &AgentRun) -> Result<LoadedAttachments, String> {
    let rows = AgentRunAttachment::query()
        .filter(AgentRunAttachment::firm_id.eq(run.firm_id) & AgentRunAttachment::run_id.eq(run.id))
        .order_by(AgentRunAttachment::id.asc())
        .get()
        .await
        .map_err(|_| "persistence_error".to_string())?;
    if rows.is_empty() {
        return Ok(LoadedAttachments {
            parts: Vec::new(),
            audit_json: None,
        });
    }

    if let Some(case_id) = run.legal_case_id {
        match resolve_case(user, run.firm_id, case_id).await {
            Ok(CaseAccess::Open(_)) => {}
            Ok(CaseAccess::Sealed { .. } | CaseAccess::NotFound) => {
                return Err("sealed_attachment_blocked".to_string());
            }
            Err(_) => return Err("persistence_error".to_string()),
        }
    }

    let mut parts = Vec::with_capacity(rows.len());
    let mut audits = Vec::with_capacity(rows.len());
    let mut total_bytes = 0_usize;

    for row in rows {
        let doc = VaultDocument::query()
            .filter(
                VaultDocument::firm_id.eq(run.firm_id)
                    & VaultDocument::id.eq(row.vault_document_id)
                    & VaultDocument::deleted_at.is_null()
                    & VaultDocument::erased_at.is_null(),
            )
            .first()
            .await
            .map_err(|_| "persistence_error".to_string())?
            .ok_or_else(|| "attachment_not_found".to_string())?;

        if let Some(case_id) = doc.legal_case_id {
            match resolve_case(user, run.firm_id, case_id).await {
                Ok(CaseAccess::Open(_)) => {}
                Ok(CaseAccess::Sealed { .. } | CaseAccess::NotFound) => {
                    return Err("sealed_attachment_blocked".to_string());
                }
                Err(_) => return Err("persistence_error".to_string()),
            }
        }

        total_bytes = total_bytes.saturating_add(usize::try_from(doc.size_bytes).unwrap_or(usize::MAX));
        if total_bytes > MAX_INLINE_RAW_BYTES {
            return Err("attachment_limit_exceeded".to_string());
        }

        let bytes = vault::contents(&doc)
            .await
            .map_err(|_| "persistence_error".to_string())?;
        let _ = vault::record_download(user.id, &doc).await;
        let part =
            content_part_for_bytes(&doc.mime_type, &bytes).ok_or_else(|| "unsupported_attachment".to_string())?;
        parts.push(part);
        audits.push(AttachmentAudit {
            vault_document_id: doc.id,
            mime_type: doc.mime_type,
            size_bytes: doc.size_bytes,
        });
    }

    let audit_json = serde_json::to_string(&audits).ok();
    Ok(LoadedAttachments { parts, audit_json })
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

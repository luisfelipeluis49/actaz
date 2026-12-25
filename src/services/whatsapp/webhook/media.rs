use std::sync::Arc;

use laravel::db;

use crate::services::vault::{self, MAX_DOCUMENT_BYTES, NewDocument};
use crate::services::whatsapp::WhatsappClient;

use super::NormalizedWebhookMessage;

pub const MEDIA_STATUS_STORED: &str = "stored";
pub const MEDIA_STATUS_REJECTED: &str = "rejected";
pub const MEDIA_STATUS_FAILED: &str = "failed";

/// Downloads inbound WhatsApp media, verifies size and magic bytes, stores encrypted in Vault, and links the message.
/// Never fails webhook processing: rejected or failed media is recorded gracefully on `whatsapp_messages`.
pub(super) async fn ingest_inbound_media(
    firm_id: i64,
    message_id: i64,
    contact_id: Option<i64>,
    parsed: &NormalizedWebhookMessage,
    client: &Arc<dyn WhatsappClient>,
) -> laravel::Result<()> {
    let Some(media_id) = parsed.media_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let downloaded = match client.download_media(media_id).await {
        Ok(media) => media,
        Err(err) => {
            let status = classify_download_error(&err);
            tracing::warn!(
                firm_id,
                message_id,
                status,
                "whatsapp inbound media download did not succeed"
            );
            return mark_media_status(firm_id, message_id, None, None, status).await;
        }
    };
    store_downloaded_media(firm_id, message_id, contact_id, parsed, downloaded).await
}

async fn store_downloaded_media(
    firm_id: i64,
    message_id: i64,
    contact_id: Option<i64>,
    parsed: &NormalizedWebhookMessage,
    downloaded: crate::services::whatsapp::DownloadedWhatsappMedia,
) -> laravel::Result<()> {
    if downloaded.bytes.is_empty() || downloaded.bytes.len() > MAX_DOCUMENT_BYTES {
        tracing::warn!(
            firm_id,
            message_id,
            "whatsapp inbound media rejected: size out of bounds"
        );
        return mark_media_status(firm_id, message_id, None, None, MEDIA_STATUS_REJECTED).await;
    }
    let declared = Some(downloaded.mime_type.as_str())
        .filter(|m| !m.trim().is_empty())
        .or_else(|| parsed.media_mime_type.as_deref().filter(|m| !m.trim().is_empty()));
    let Some(sniffed_mime) = vault::sniff_multimodal_mime(&downloaded.bytes, declared) else {
        tracing::warn!(
            firm_id,
            message_id,
            "whatsapp inbound media rejected: unsupported or spoofed MIME"
        );
        return mark_media_status(firm_id, message_id, None, None, MEDIA_STATUS_REJECTED).await;
    };
    persist_in_vault(firm_id, message_id, contact_id, parsed, downloaded.bytes, sniffed_mime).await
}

async fn persist_in_vault(
    firm_id: i64,
    message_id: i64,
    contact_id: Option<i64>,
    parsed: &NormalizedWebhookMessage,
    bytes: Vec<u8>,
    sniffed_mime: &str,
) -> laravel::Result<()> {
    let title = media_document_title(parsed);
    let input = NewDocument {
        title: &title,
        kind: "other",
        legal_case_id: None,
        contact_id,
        uploaded_by_id: None,
        retention_obligation: false,
        source_filing_proof_id: None,
        record_upload: false,
    };
    match vault::store_attachment_bytes(firm_id, input, bytes, Some(sniffed_mime)).await {
        Ok(doc) => {
            mark_media_status(
                firm_id,
                message_id,
                Some(doc.id),
                Some(&doc.mime_type),
                MEDIA_STATUS_STORED,
            )
            .await
        }
        Err(_) => {
            tracing::warn!(firm_id, message_id, "whatsapp inbound media failed to persist in vault");
            mark_media_status(firm_id, message_id, None, None, MEDIA_STATUS_FAILED).await
        }
    }
}

fn classify_download_error(err: &laravel::Error) -> &'static str {
    if err.status().is_client_error() {
        MEDIA_STATUS_REJECTED
    } else {
        MEDIA_STATUS_FAILED
    }
}

/// How the title of media without a file name begins; the ID of the message and a closing bracket follow. With the
/// bracket, because a person may well name a file "Anexo WhatsApp do contrato".
pub const UNNAMED_MEDIA_TITLE: &str = "Anexo WhatsApp (";

fn media_document_title(parsed: &NormalizedWebhookMessage) -> String {
    if let Some(name) = parsed
        .media_filename
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let safe: String = name.chars().filter(|c| !c.is_control()).take(120).collect();
        if !safe.is_empty() {
            return format!("WhatsApp - {safe}");
        }
    }
    let suffix: String = parsed.wamid.chars().take(48).collect();
    format!("{UNNAMED_MEDIA_TITLE}{suffix})")
}

async fn mark_media_status(
    firm_id: i64,
    message_id: i64,
    vault_document_id: Option<i64>,
    media_mime_type: Option<&str>,
    media_status: &str,
) -> laravel::Result<()> {
    db::query!(
        "UPDATE whatsapp_messages
         SET vault_document_id = {vault_document_id},
             media_mime_type = {media_mime_type},
             media_status = {media_status},
             updated_at = now()
         WHERE firm_id = {firm_id} AND id = {message_id}"
    )
    .update()
    .await?;
    Ok(())
}

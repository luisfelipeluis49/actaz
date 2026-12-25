use laravel::crypt;
use laravel::db;
use laravel::storage;

use crate::models::WhatsappThread;
use crate::services::vault;

/// Scrubs or deletes WhatsApp data during CRM contact erasure or anonymization (ADR 0030).
pub async fn scrub_for_contact(
    firm_id: i64,
    contact_id: i64,
    erase_completely: bool,
    placeholder: &str,
) -> laravel::Result<()> {
    let threads = WhatsappThread::query()
        .filter(WhatsappThread::firm_id.eq(firm_id) & WhatsappThread::contact_id.eq(Some(contact_id)))
        .get()
        .await?;
    // Before the messages go: they are what leads to these conversations.
    forget_in_threads_of_others(firm_id, contact_id).await?;
    if erase_completely {
        erase(firm_id, contact_id, &threads).await
    } else {
        anonymize(firm_id, contact_id, &threads, placeholder).await
    }
}

/// A person who has the former number of another contact wrote in a conversation that stays linked to that contact
/// (`whatsapp::sender`). It keeps the messages of the other contact, but nothing that this person told the assistant.
async fn forget_in_threads_of_others(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let hashes = db::query!(
        "UPDATE whatsapp_threads t SET contact_name_encrypted = NULL, ai_intake_state_encrypted = NULL
         WHERE t.firm_id = {firm_id} AND t.contact_id IS DISTINCT FROM {contact_id}
           AND EXISTS (SELECT 1 FROM whatsapp_messages m
                       WHERE m.firm_id = t.firm_id AND m.thread_id = t.id AND m.contact_id = {contact_id})
         RETURNING t.phone_hash"
    )
    .select_as::<(String,)>()
    .await?;
    for (hash,) in hashes {
        db::query!("DELETE FROM whatsapp_webhook_events WHERE firm_id = {firm_id} AND phone_hash = {hash}")
            .delete()
            .await?;
    }
    Ok(())
}

async fn erase(firm_id: i64, contact_id: i64, threads: &[WhatsappThread]) -> laravel::Result<()> {
    erase_unlinked_media_documents(firm_id, contact_id).await?;
    db::query!(
        "DELETE FROM whatsapp_messages
         WHERE firm_id = {firm_id}
           AND (contact_id = {contact_id}
                OR thread_id IN (SELECT id FROM whatsapp_threads WHERE firm_id = {firm_id} AND contact_id = {contact_id}))"
    )
    .delete()
    .await?;
    for hash in threads.iter().map(|t| &t.phone_hash) {
        db::query!(
            "DELETE FROM whatsapp_webhook_events
             WHERE firm_id = {firm_id} AND phone_hash = {hash}"
        )
        .delete()
        .await?;
    }
    db::query!("DELETE FROM whatsapp_threads WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .delete()
        .await?;
    Ok(())
}

async fn anonymize(
    firm_id: i64,
    contact_id: i64,
    threads: &[WhatsappThread],
    placeholder: &str,
) -> laravel::Result<()> {
    erase_unlinked_media_documents(firm_id, contact_id).await?;
    let scrubbed = crypt::encrypt_string(placeholder)?;
    let scrubbed_event_payload = crypt::encrypt_string(&placeholder_event_payload(placeholder).to_string())?;

    db::query!(
        "UPDATE whatsapp_messages
         SET body_encrypted = {scrubbed},
             vault_document_id = NULL,
             media_mime_type = NULL,
             media_status = NULL
         WHERE firm_id = {firm_id}
           AND (contact_id = {contact_id}
                OR thread_id IN (SELECT id FROM whatsapp_threads WHERE firm_id = {firm_id} AND contact_id = {contact_id}))"
    )
    .update()
    .await?;

    for hash in threads.iter().map(|t| &t.phone_hash) {
        db::query!(
            "UPDATE whatsapp_webhook_events
             SET phone_hash = NULL, payload_encrypted = {scrubbed_event_payload}
             WHERE firm_id = {firm_id} AND phone_hash = {hash}"
        )
        .update()
        .await?;
    }

    anonymize_threads(firm_id, threads, &scrubbed).await
}

/// Erases any unlinked (`contact_id IS NULL`) Vault media documents referenced by this contact's WhatsApp messages
/// so they are never orphaned when the messages are deleted or anonymized.
async fn erase_unlinked_media_documents(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let rows = db::query!(
        "SELECT DISTINCT m.vault_document_id AS doc_id
         FROM whatsapp_messages m
         JOIN vault_documents d ON d.firm_id = m.firm_id AND d.id = m.vault_document_id
         WHERE m.firm_id = {firm_id}
           AND (m.contact_id = {contact_id}
                OR m.thread_id IN (SELECT id FROM whatsapp_threads WHERE firm_id = {firm_id} AND contact_id = {contact_id}))
           AND m.vault_document_id IS NOT NULL
           AND d.contact_id IS NULL
           AND d.legal_case_id IS NULL
           AND d.erased_at IS NULL
           AND d.retention_obligation = false"
    )
    .select_as::<(i64,)>()
    .await?;
    let doc_ids: Vec<i64> = rows.into_iter().map(|(id,)| id).collect();
    if doc_ids.is_empty() {
        return Ok(());
    }
    let paths = db::transaction(async |tx| {
        let mut collected = Vec::new();
        for doc_id in &doc_ids {
            collected.extend(vault::erase_document_and_versions_in(tx, firm_id, *doc_id).await?);
        }
        Ok(collected)
    })
    .await?;
    for (disk, path) in paths {
        if let Ok(store) = storage::disk(&disk) {
            let _ = store.delete(&path).await;
        }
    }
    Ok(())
}

async fn anonymize_threads(firm_id: i64, threads: &[WhatsappThread], scrubbed: &str) -> laravel::Result<()> {
    for thread in threads {
        let anonymized_hash = format!("erased:{}", thread.id);
        let tid = thread.id;
        db::query!(
            "UPDATE whatsapp_threads
             SET phone_hash = {anonymized_hash},
                 phone_encrypted = {scrubbed},
                 contact_name_encrypted = NULL,
                 ai_intake_state_encrypted = NULL
             WHERE firm_id = {firm_id} AND id = {tid}"
        )
        .update()
        .await?;
    }
    Ok(())
}

fn placeholder_event_payload(placeholder: &str) -> serde_json::Value {
    serde_json::json!({
        "wamid": placeholder,
        "from": placeholder,
        "timestamp": 0,
        "message_type": "text",
        "body": placeholder,
        "profile_name": null
    })
}

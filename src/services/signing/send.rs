use std::sync::Arc;

use laravel::db::{self, query};
use serde_json::json;
use subtle::ConstantTimeEq;

use crate::models::signature::{STATUS_FAILED, STATUS_PENDING, STATUS_SENDING, STATUS_SENT, is_terminal};
use crate::models::vault_document::STATE_APROVADO;
use crate::models::{VaultDocument, record_activity};
use crate::services::vault;

use super::locks::{
    document_is_sendable, load_signers, lock_document, lock_request, log_event, resolve_signer_contact,
};
use super::{
    NewSigner, OutboundDocument, OutboundSigner, PDF_MIME, RequestRow, STALE_SENDING_MINUTES, SUBJECT_TYPE, Signer,
    check_revision, conflict, invalid, new_secret, sha256_hex, validate_signers,
};

const PREPARE_FAILED: &str = "Não foi possível preparar o documento para assinatura.";

/// Creates a pending request. The pinned SHA-256 and version number are the ones the member reviews before sending.
pub async fn create(
    firm_id: i64,
    actor_user_id: i64,
    document_id: i64,
    signers: &[NewSigner<'_>],
) -> laravel::Result<i64> {
    validate_signers(signers)?;
    let mut sealed_signers: Vec<(String, String, Option<i64>)> = Vec::with_capacity(signers.len());
    for signer in signers {
        sealed_signers.push((
            laravel::crypt::encrypt_string(signer.name.trim())?,
            laravel::crypt::encrypt_string(signer.email.trim())?,
            signer.contact_id,
        ));
    }
    let plain_emails: Vec<String> = signers
        .iter()
        .map(|signer| signer.email.trim().to_lowercase())
        .collect();

    Box::pin(db::transaction(async |_| {
        let id = insert_pending_request(firm_id, actor_user_id, document_id).await?;
        insert_signers(firm_id, id, &sealed_signers, &plain_emails).await?;
        log_event(firm_id, id, "criada", None, Some(STATUS_PENDING), Some(actor_user_id)).await?;
        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            "signature.created",
            Some(SUBJECT_TYPE),
            Some(id),
            json!({ "signers": sealed_signers.len() }),
        )
        .await?;
        Ok(id)
    }))
    .await
}

/// Locks the approved PDF in the Vault and inserts the request pinned to its current version and SHA-256.
async fn insert_pending_request(firm_id: i64, actor_user_id: i64, document_id: i64) -> laravel::Result<i64> {
    let Some(doc) = lock_document(firm_id, document_id).await? else {
        return Err(laravel::abort(404));
    };
    if !document_is_sendable(&doc).await? {
        return Err(laravel::abort(404));
    }
    if doc.mime_type != PDF_MIME {
        return Err(invalid(
            "vault_document_id",
            "Envie para assinatura apenas documentos em PDF.",
        ));
    }
    if doc.lifecycle_state != STATE_APROVADO {
        return Err(invalid(
            "vault_document_id",
            "Só documentos aprovados podem ser enviados para assinatura.",
        ));
    }

    let version = doc.current_version_number;
    let sha = doc.sha256.clone();
    query!(
        "INSERT INTO signature_requests
            (firm_id, vault_document_id, vault_version_number, pre_sign_sha256, status, created_by_user_id)
            VALUES ({firm_id}, {document_id}, {version}, {sha}, 'pending', {actor_user_id})
            RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

async fn insert_signers(
    firm_id: i64,
    id: i64,
    sealed_signers: &[(String, String, Option<i64>)],
    plain_emails: &[String],
) -> laravel::Result<()> {
    for (index, (name, email, contact_id)) in sealed_signers.iter().enumerate() {
        let position = i32::try_from(index + 1).map_err(|_| laravel::abort(500))?;
        // Link the signer to a contact of the SAME firm, so merge, erasure and LGPD export follow it: the contact the
        // caller named, else the one whose e-mail matches.
        let contact_id = resolve_signer_contact(firm_id, *contact_id, plain_emails[index].as_str()).await?;
        query!(
            "INSERT INTO signature_signers (firm_id, request_id, position, name_encrypted, email_encrypted, contact_id)
                VALUES ({firm_id}, {id}, {position}, {name}, {email}, {contact_id})"
        )
        .statement()
        .await?;
    }
    Ok(())
}

/// Sends a pending request. Three steps, so no row lock is held during the provider call:
/// 1. claim under lock (revision, status, SHA-256 confirmation, document gates) → `sending`;
/// 2. provider call on the exact pinned bytes;
/// 3. record `sent` with the provider reference and the hash of the callback secret, or `failed` on error.
pub async fn send(
    firm_id: i64,
    actor_user_id: i64,
    id: i64,
    expected_revision: i64,
    confirmed_sha256: &str,
    signer: Arc<dyn Signer>,
    app_url: &str,
) -> laravel::Result<()> {
    let confirmed = confirmed_sha256.trim().to_string();
    let (document_id, signers) = Box::pin(db::transaction(async |_| {
        claim_for_sending(firm_id, actor_user_id, id, expected_revision, &confirmed).await
    }))
    .await?;

    let Some(pdf) = read_pinned_pdf(firm_id, document_id, &confirmed).await? else {
        mark_failed(firm_id, id, "falha_leitura", Some(actor_user_id)).await?;
        return Err(laravel::abort_with(500, PREPARE_FAILED));
    };

    let secret = new_secret();
    let sent = call_provider(&*signer, &pdf, id, &signers, &callback_url_for(app_url, &secret)).await;

    match sent {
        Ok(provider_ref) => {
            let token_hash = sha256_hex(secret.as_bytes());
            let provider = signer.provider();
            record_sent(firm_id, actor_user_id, id, provider, &provider_ref, &token_hash).await
        }
        Err(err) => {
            mark_failed(firm_id, id, "falha_envio", Some(actor_user_id)).await?;
            Err(err)
        }
    }
}

fn callback_url_for(app_url: &str, secret: &str) -> String {
    format!(
        "{}/webhooks/assinaturas/zapsign?secret={secret}",
        app_url.trim_end_matches('/')
    )
}

/// Step 2 of [`send`]: the provider call on the exact pinned bytes.
async fn call_provider(
    signer: &dyn Signer,
    pdf: &[u8],
    id: i64,
    signers: &[(String, String)],
    callback_url: &str,
) -> laravel::Result<String> {
    let external_ref = format!("actaz-assinatura-{id}");
    let outbound: Vec<OutboundSigner<'_>> = signers
        .iter()
        .map(|(name, email)| OutboundSigner { name, email })
        .collect();
    signer
        .send(OutboundDocument {
            pdf,
            external_ref: &external_ref,
            signers: &outbound,
            callback_url,
        })
        .await
}

/// Step 1 of [`send`]: validates the request and its Vault document under lock and moves it to `sending`.
async fn claim_for_sending(
    firm_id: i64,
    actor_user_id: i64,
    id: i64,
    expected_revision: i64,
    confirmed: &str,
) -> laravel::Result<(i64, Vec<(String, String)>)> {
    let row = lock_request(firm_id, id).await?;
    check_revision(&row, expected_revision)?;
    check_claimable(&row, confirmed)?;
    let document_id = check_document(firm_id, &row).await?;
    let signers = load_signers(firm_id, id).await?;
    let sending = STATUS_SENDING;
    query!(
        "UPDATE signature_requests SET status = {sending}, sent_by_user_id = {actor_user_id},
                revision = revision + 1, updated_at = now()
            WHERE firm_id = {firm_id} AND id = {id}"
    )
    .update()
    .await?;
    log_event(
        firm_id,
        id,
        "envio_iniciado",
        Some(STATUS_PENDING),
        Some(sending),
        Some(actor_user_id),
    )
    .await?;
    Ok((document_id, signers))
}

/// The request is still pending and the confirmed SHA-256 matches the pinned one.
fn check_claimable(row: &RequestRow, confirmed: &str) -> laravel::Result<()> {
    if row.status != STATUS_PENDING {
        return Err(conflict("Esta solicitação já foi enviada ou encerrada."));
    }
    if !bool::from(row.pre_sign_sha256.as_bytes().ct_eq(confirmed.as_bytes())) {
        return Err(invalid(
            "confirmed_sha256",
            "A impressão digital (SHA-256) confirmada não confere com o documento.",
        ));
    }
    Ok(())
}

/// The Vault document is still there, sendable and unchanged since the request was created; returns its id.
async fn check_document(firm_id: i64, row: &RequestRow) -> laravel::Result<i64> {
    let removed = || conflict("O documento desta solicitação foi removido do Cofre.");
    let document_id = row.vault_document_id.ok_or_else(removed)?;
    let doc = lock_document(firm_id, document_id).await?.ok_or_else(removed)?;
    if !document_is_sendable(&doc).await? {
        return Err(laravel::abort(404));
    }
    if doc.lifecycle_state != STATE_APROVADO
        || doc.current_version_number != row.vault_version_number
        || doc.sha256 != row.pre_sign_sha256
    {
        return Err(conflict(
            "O documento mudou desde a criação desta solicitação. Crie uma nova solicitação.",
        ));
    }
    Ok(document_id)
}

/// The Vault bytes of the document, or `None` when they are missing, unreadable or no longer match the confirmed hash.
async fn read_pinned_pdf(firm_id: i64, document_id: i64, confirmed: &str) -> laravel::Result<Option<Vec<u8>>> {
    let document = VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(document_id))
        .first()
        .await?;
    let Some(document) = document else {
        return Ok(None);
    };
    Ok(vault::contents(&document)
        .await
        .ok()
        .filter(|bytes| sha256_hex(bytes) == confirmed))
}

/// Step 3 of [`send`] on success: `sending` → `sent` with the provider reference and the callback secret hash.
async fn record_sent(
    firm_id: i64,
    actor_user_id: i64,
    id: i64,
    provider: &str,
    provider_ref: &str,
    token_hash: &str,
) -> laravel::Result<()> {
    Box::pin(db::transaction(async |_| {
        mark_sent(firm_id, id, provider, provider_ref, token_hash).await?;
        let (sending, sent) = (Some(STATUS_SENDING), Some(STATUS_SENT));
        log_event(firm_id, id, "enviada", sending, sent, Some(actor_user_id)).await?;
        let details = json!({ "provider": provider });
        let subject = Some(SUBJECT_TYPE);
        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            "signature.sent",
            subject,
            Some(id),
            details,
        )
        .await?;
        Ok(())
    }))
    .await
}

async fn mark_sent(firm_id: i64, id: i64, provider: &str, provider_ref: &str, token_hash: &str) -> laravel::Result<()> {
    let (sent_status, sending) = (STATUS_SENT, STATUS_SENDING);
    query!(
        "UPDATE signature_requests SET status = {sent_status}, provider = {provider},
                provider_ref = {provider_ref}, callback_token_sha256 = {token_hash}, sent_at = now(),
                revision = revision + 1, updated_at = now()
            WHERE firm_id = {firm_id} AND id = {id} AND status = {sending}"
    )
    .update()
    .await?;
    Ok(())
}

/// `sending` or `sent` → `failed` (terminal). Used when the provider rejects the document or a read fails.
pub(super) async fn mark_failed(
    firm_id: i64,
    id: i64,
    reason: &str,
    actor_user_id: Option<i64>,
) -> laravel::Result<()> {
    Box::pin(db::transaction(async |_| {
        let row = lock_request(firm_id, id).await?;
        if is_terminal(&row.status) {
            return Ok(());
        }
        mark_failed_in_tx(firm_id, id, &row.status, reason, actor_user_id).await
    }))
    .await
}

pub(super) async fn mark_failed_in_tx(
    firm_id: i64,
    id: i64,
    from: &str,
    reason: &str,
    actor_user_id: Option<i64>,
) -> laravel::Result<()> {
    let failed = STATUS_FAILED;
    query!(
        "UPDATE signature_requests SET status = {failed}, revision = revision + 1, updated_at = now()
            WHERE firm_id = {firm_id} AND id = {id}"
    )
    .update()
    .await?;
    log_event(firm_id, id, reason, Some(from), Some(failed), actor_user_id).await
}

/// Marks every request stuck in `sending` for longer than [`STALE_SENDING_MINUTES`] as `failed` (terminal), logging the
/// `envio_expirado` event. Idempotent: a request that moved on in the meantime is skipped under its row lock.
pub async fn sweep_stale_sending() -> laravel::Result<u64> {
    let minutes = STALE_SENDING_MINUTES;
    let stale = query!(
        "SELECT firm_id, id FROM signature_requests
            WHERE status = 'sending' AND updated_at < now() - make_interval(mins => {minutes})
            ORDER BY id LIMIT 500"
    )
    .select_as::<(i64, i64)>()
    .await?;
    let mut failed = 0_u64;
    for (firm_id, id) in stale {
        let marked = Box::pin(db::transaction(async |_| {
            let row = lock_request(firm_id, id).await?;
            let still_stale = row.status == STATUS_SENDING
                && query!(
                    "SELECT updated_at < now() - make_interval(mins => {minutes})
                        FROM signature_requests WHERE firm_id = {firm_id} AND id = {id}"
                )
                .scalar::<bool>()
                .await?
                .unwrap_or(false);
            if !still_stale {
                return Ok(false);
            }
            mark_failed_in_tx(firm_id, id, STATUS_SENDING, "envio_expirado", None).await?;
            Ok(true)
        }))
        .await?;
        if marked {
            failed += 1;
        }
    }
    Ok(failed)
}

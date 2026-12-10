//! Electronic signatures through a hosted provider (#67, ADR 0068).
//!
//! A human member with `assinaturas.gerir` sends one approved, normal-confidentiality PDF from the Vault to a signing
//! provider behind the [`Signer`] trait. The provider returns a reference; the callback (or a manual "consultar")
//! attaches the signed PDF as a NEW Vault version and moves the document to `assinado`. Agents never create, send or
//! approve a request (AGENTS.md §5.6). Sealed and confidential documents are never sent to a hosted provider.
//!
//! Every mutation runs under `SELECT ... FOR UPDATE` in the same transaction as its revision and status checks. The
//! state machine is one-way: a terminal request (signed, refused, cancelled, failed) rejects further transitions, and
//! a replayed callback is a 200 no-op that appends no event.

pub mod fake;
pub mod zapsign;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use laravel::crypt::Encrypted;
use laravel::db::{self, AnyTransaction, FromRow, query};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::config::services::Signatures as SignaturesConfig;
use crate::models::signature::{
    MAX_SIGNERS, STATUS_CANCELLED, STATUS_FAILED, STATUS_PENDING, STATUS_REFUSED, STATUS_SENDING, STATUS_SENT,
    STATUS_SIGNED, is_terminal,
};
use crate::models::vault_document::{STATE_APROVADO, STATE_ASSINADO};
use crate::models::{LEVEL_NORMAL, SignatureRequest, User, VaultDocument, record_activity};
use crate::services::vault;

pub use fake::{FakeSigner, NoNetworkSigner, SentRecord};
pub use zapsign::ZapSignSigner;

pub const SUBJECT_TYPE: &str = "SignatureRequest";
pub const SIGNED_REASON: &str = "Assinatura eletrônica concluída pelo provedor (#67)";
const SCRUBBED: &str = "[removido]";
const PDF_MIME: &str = "application/pdf";
/// A request claimed for sending (`sending`) for longer than this is abandoned: its sender crashed before the provider call.
pub const STALE_SENDING_MINUTES: i32 = 15;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// One signer as the provider needs it. Plaintext leaves ActaZ only here, and only for the signers of the request.
pub struct OutboundSigner<'a> {
    pub name: &'a str,
    pub email: &'a str,
}

/// The exact bytes whose SHA-256 the member confirmed. `external_ref` carries no personal data.
pub struct OutboundDocument<'a> {
    pub pdf: &'a [u8],
    pub external_ref: &'a str,
    pub signers: &'a [OutboundSigner<'a>],
    pub callback_url: &'a str,
}

/// What the provider reports for one document.
#[derive(Clone, Debug)]
pub enum ProviderState {
    Pending,
    Refused,
    Signed(Vec<u8>),
}

/// Provider abstraction. Dyn-compatible on purpose: handlers hold `Arc<dyn Signer>`.
pub trait Signer: Send + Sync {
    fn provider(&self) -> &'static str;
    /// Sends the PDF and returns the provider's reference for it.
    fn send<'a>(&'a self, document: OutboundDocument<'a>) -> BoxFuture<'a, laravel::Result<String>>;
    fn fetch<'a>(&'a self, provider_ref: &'a str) -> BoxFuture<'a, laravel::Result<ProviderState>>;
}

/// Container-bound override for tests (`FakeSigner`). Without it the configured ZapSign adapter is used, or nothing
/// when no token is set, in which case the page says "assinatura não configurada".
#[derive(Clone, Default)]
pub struct SignerOverride(pub Option<Arc<dyn Signer>>);

/// Picks the signer for this request. `None` means the feature is disabled.
pub fn resolve_signer(over: &SignerOverride, config: &SignaturesConfig) -> laravel::Result<Option<Arc<dyn Signer>>> {
    if let Some(signer) = over.0.clone() {
        return Ok(Some(signer));
    }
    if !config.is_configured() {
        return Ok(None);
    }
    let token = config.zapsign_api_token.as_deref().unwrap_or_default();
    let signer = ZapSignSigner::new(&config.zapsign_base_url, token)?;
    Ok(Some(Arc::new(signer)))
}

pub struct NewSigner<'a> {
    pub name: &'a str,
    pub email: &'a str,
    pub contact_id: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SignerView {
    pub position: i32,
    pub name: String,
    pub email: String,
    pub status: String,
    pub signed_at: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct EventView {
    pub action: String,
    pub from_status: Option<String>,
    pub to_status: Option<String>,
    pub actor: Option<String>,
    pub created_at: String,
}

#[derive(FromRow)]
struct RequestRow {
    status: String,
    revision: i64,
    vault_document_id: Option<i64>,
    vault_version_number: i32,
    pre_sign_sha256: String,
    provider_ref: Option<String>,
    sent_by_user_id: Option<i64>,
}

#[derive(FromRow)]
struct DocumentLock {
    firm_id: i64,
    current_version_number: i32,
    lifecycle_state: String,
    confidentiality_level: String,
    legal_case_id: Option<i64>,
    sha256: String,
    mime_type: String,
    title_encrypted: String,
    data_key_encrypted: String,
}

#[derive(FromRow)]
struct SignerRow {
    position: i32,
    name_encrypted: Encrypted<String>,
    email_encrypted: Encrypted<String>,
    status: String,
    signed_at: Option<String>,
}

#[derive(FromRow)]
struct SignerSecrets {
    name_encrypted: Encrypted<String>,
    email_encrypted: Encrypted<String>,
}

#[derive(FromRow)]
struct EventRow {
    action: String,
    from_status: Option<String>,
    to_status: Option<String>,
    actor: Option<String>,
    created_at: String,
}

#[derive(FromRow)]
struct ExportRow {
    request_status: String,
    signer_status: String,
    signed_at: Option<String>,
}

fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = laravel::validation::InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

fn conflict(message: &'static str) -> laravel::Error {
    laravel::abort_with(409, message)
}

fn check_revision(row: &RequestRow, expected: i64) -> laravel::Result<()> {
    if row.revision != expected {
        return Err(conflict(
            "Esta solicitação foi alterada em outra aba. Recarregue a página e tente novamente.",
        ));
    }
    Ok(())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// A 256-bit random secret for one callback URL. Only its SHA-256 is stored.
fn new_secret() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

fn valid_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && email.len() <= 254
        && !email.contains(char::is_whitespace)
}

fn validate_signers(signers: &[NewSigner<'_>]) -> laravel::Result<()> {
    if signers.is_empty() {
        return Err(invalid("signers", "Adicione pelo menos um signatário."));
    }
    if signers.len() > MAX_SIGNERS {
        return Err(invalid("signers", "Cada solicitação aceita até 10 signatários."));
    }
    for signer in signers {
        let name = signer.name.trim();
        if name.is_empty() || name.chars().count() > 120 {
            return Err(invalid(
                "signers",
                "Informe o nome de cada signatário (até 120 caracteres).",
            ));
        }
        if !valid_email(signer.email.trim()) {
            return Err(invalid("signers", "Informe um e-mail válido para cada signatário."));
        }
    }
    Ok(())
}

/// A Vault document with an open signature request (`pending`, `sending` or `sent`) is frozen: a lifecycle change, a
/// new version, a restore, a reopening or a deletion would make the request's pinned bytes stale, and the signed PDF
/// would be discarded when the provider calls back. Callers hold the document's row lock, and
/// [`create`] and `finalize_signed` take the same lock, so the check and the change cannot interleave.
pub async fn ensure_no_open_request_in(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    document_id: i64,
) -> laravel::Result<()> {
    let open = tx
        .query(
            "SELECT EXISTS(SELECT 1 FROM signature_requests
                WHERE firm_id = $1 AND vault_document_id = $2 AND status IN ('pending', 'sending', 'sent'))",
        )
        .bind(firm_id)
        .bind(document_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if open {
        return Err(invalid(
            "document",
            "Este documento tem uma solicitação de assinatura em aberto. Cancele ou conclua a solicitação antes de alterá-lo.",
        ));
    }
    Ok(())
}

/// Reads a request without a lock (status checks that do not gate a mutation).
async fn read_request(firm_id: i64, id: i64) -> laravel::Result<RequestRow> {
    query!(
        "SELECT status, revision, vault_document_id, vault_version_number, pre_sign_sha256,
                provider_ref, sent_by_user_id
            FROM signature_requests
            WHERE firm_id = {firm_id} AND id = {id}"
    )
    .select_as::<RequestRow>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))
}

/// Locks a request for the rest of the surrounding transaction.
async fn lock_request(firm_id: i64, id: i64) -> laravel::Result<RequestRow> {
    query!(
        "SELECT status, revision, vault_document_id, vault_version_number, pre_sign_sha256,
                provider_ref, sent_by_user_id
            FROM signature_requests
            WHERE firm_id = {firm_id} AND id = {id}
            FOR UPDATE"
    )
    .select_as::<RequestRow>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))
}

/// Locks the Vault document and returns it, or `None` when it is erased or deleted.
async fn lock_document(firm_id: i64, document_id: i64) -> laravel::Result<Option<DocumentLock>> {
    Ok(query!(
        "SELECT firm_id, current_version_number, lifecycle_state, confidentiality_level, legal_case_id, sha256,
                mime_type, title_encrypted, data_key_encrypted
            FROM vault_documents
            WHERE firm_id = {firm_id} AND id = {document_id} AND deleted_at IS NULL AND erased_at IS NULL
            FOR UPDATE"
    )
    .select_as::<DocumentLock>()
    .await?
    .into_iter()
    .next())
}

async fn case_is_sealed(firm_id: i64, case_id: i64) -> laravel::Result<bool> {
    let sealed = query!("SELECT is_sealed FROM legal_cases WHERE firm_id = {firm_id} AND id = {case_id}")
        .scalar::<bool>()
        .await?;
    Ok(sealed.unwrap_or(true))
}

/// Confidentiality gate (AGENTS.md §5, ADR 0068): sigiloso and confidencial documents, and documents of a sealed case,
/// are indistinguishable from documents that do not exist. The caller maps `false` to a 404.
async fn document_is_sendable(doc: &DocumentLock) -> laravel::Result<bool> {
    if doc.confidentiality_level != LEVEL_NORMAL {
        return Ok(false);
    }
    if let Some(case_id) = doc.legal_case_id
        && case_is_sealed(doc.firm_id, case_id).await?
    {
        return Ok(false);
    }
    Ok(true)
}

async fn log_event(
    firm_id: i64,
    request_id: i64,
    action: &str,
    from: Option<&str>,
    to: Option<&str>,
    actor_user_id: Option<i64>,
) -> laravel::Result<()> {
    query!(
        "INSERT INTO signature_events (firm_id, request_id, action, from_status, to_status, actor_user_id)
            VALUES ({firm_id}, {request_id}, {action}, {from}, {to}, {actor_user_id})"
    )
    .statement()
    .await?;
    Ok(())
}

async fn load_signers(firm_id: i64, request_id: i64) -> laravel::Result<Vec<(String, String)>> {
    let rows = query!(
        "SELECT name_encrypted, email_encrypted FROM signature_signers
            WHERE firm_id = {firm_id} AND request_id = {request_id} ORDER BY position"
    )
    .select_as::<SignerSecrets>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            (
                row.name_encrypted.as_str().to_string(),
                row.email_encrypted.as_str().to_string(),
            )
        })
        .collect())
}

/// The contact a signer belongs to, always of `firm_id`. An explicit id must exist in the firm (else a validation error,
/// never a hint about other firms); with none, the oldest non-anonymized contact with the same e-mail is used.
async fn resolve_signer_contact(
    firm_id: i64,
    explicit: Option<i64>,
    email_lower: &str,
) -> laravel::Result<Option<i64>> {
    if let Some(contact_id) = explicit {
        let found = query!("SELECT id FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id}")
            .scalar::<i64>()
            .await?;
        return match found {
            Some(id) => Ok(Some(id)),
            None => Err(invalid("signers", "Contato do signatário não encontrado.")),
        };
    }
    query!(
        "SELECT id FROM contacts
            WHERE firm_id = {firm_id} AND anonymized_at IS NULL AND lower(email) = {email_lower}
            ORDER BY id LIMIT 1"
    )
    .scalar::<i64>()
    .await
}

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
    let signer_count = signers.len();
    let plain_emails: Vec<String> = signers
        .iter()
        .map(|signer| signer.email.trim().to_lowercase())
        .collect();

    Box::pin(db::transaction(async |_| {
        let Some(doc) = lock_document(firm_id, document_id).await? else {
            return Err(laravel::abort(404));
        };
        if !document_is_sendable(&doc).await? {
            return Err(laravel::abort(404));
        }
        if doc.mime_type != PDF_MIME {
            return Err(invalid("vault_document_id", "Envie para assinatura apenas documentos em PDF."));
        }
        if doc.lifecycle_state != STATE_APROVADO {
            return Err(invalid(
                "vault_document_id",
                "Só documentos aprovados podem ser enviados para assinatura.",
            ));
        }

        let version = doc.current_version_number;
        let sha = doc.sha256.clone();
        let id = query!(
            "INSERT INTO signature_requests
                (firm_id, vault_document_id, vault_version_number, pre_sign_sha256, status, created_by_user_id)
                VALUES ({firm_id}, {document_id}, {version}, {sha}, 'pending', {actor_user_id})
                RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;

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
        log_event(firm_id, id, "criada", None, Some(STATUS_PENDING), Some(actor_user_id)).await?;
        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            "signature.created",
            Some(SUBJECT_TYPE),
            Some(id),
            json!({ "signers": signer_count }),
        )
        .await?;
        Ok(id)
    }))
    .await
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
        let row = lock_request(firm_id, id).await?;
        check_revision(&row, expected_revision)?;
        if row.status != STATUS_PENDING {
            return Err(conflict("Esta solicitação já foi enviada ou encerrada."));
        }
        if !bool::from(row.pre_sign_sha256.as_bytes().ct_eq(confirmed.as_bytes())) {
            return Err(invalid(
                "confirmed_sha256",
                "A impressão digital (SHA-256) confirmada não confere com o documento.",
            ));
        }
        let Some(document_id) = row.vault_document_id else {
            return Err(conflict("O documento desta solicitação foi removido do Cofre."));
        };
        let Some(doc) = lock_document(firm_id, document_id).await? else {
            return Err(conflict("O documento desta solicitação foi removido do Cofre."));
        };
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
    }))
    .await?;

    let document = VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(document_id))
        .first()
        .await?;
    let read = match document {
        Some(document) => vault::contents(&document).await,
        None => Err(conflict("O documento desta solicitação foi removido do Cofre.")),
    };
    let pdf = match read {
        Ok(bytes) if sha256_hex(&bytes) == confirmed => bytes,
        _ => {
            mark_failed(firm_id, id, "falha_leitura", Some(actor_user_id)).await?;
            return Err(laravel::abort_with(
                500,
                "Não foi possível preparar o documento para assinatura.",
            ));
        }
    };

    let secret = new_secret();
    let callback_url = format!(
        "{}/webhooks/assinaturas/zapsign?secret={secret}",
        app_url.trim_end_matches('/')
    );
    let external_ref = format!("actaz-assinatura-{id}");
    let outbound: Vec<OutboundSigner<'_>> = signers
        .iter()
        .map(|(name, email)| OutboundSigner { name, email })
        .collect();
    let sent = signer
        .send(OutboundDocument {
            pdf: &pdf,
            external_ref: &external_ref,
            signers: &outbound,
            callback_url: &callback_url,
        })
        .await;

    match sent {
        Ok(provider_ref) => {
            let token_hash = sha256_hex(secret.as_bytes());
            let provider = signer.provider();
            let sent_status = STATUS_SENT;
            let sending = STATUS_SENDING;
            Box::pin(db::transaction(async |_| {
                query!(
                    "UPDATE signature_requests SET status = {sent_status}, provider = {provider},
                            provider_ref = {provider_ref}, callback_token_sha256 = {token_hash}, sent_at = now(),
                            revision = revision + 1, updated_at = now()
                        WHERE firm_id = {firm_id} AND id = {id} AND status = {sending}"
                )
                .update()
                .await?;
                log_event(
                    firm_id,
                    id,
                    "enviada",
                    Some(sending),
                    Some(sent_status),
                    Some(actor_user_id),
                )
                .await?;
                record_activity(
                    Some(firm_id),
                    Some(actor_user_id),
                    "signature.sent",
                    Some(SUBJECT_TYPE),
                    Some(id),
                    json!({ "provider": provider }),
                )
                .await?;
                Ok(())
            }))
            .await
        }
        Err(err) => {
            mark_failed(firm_id, id, "falha_envio", Some(actor_user_id)).await?;
            Err(err)
        }
    }
}

/// `sending` or `sent` → `failed` (terminal). Used when the provider rejects the document or a read fails.
async fn mark_failed(firm_id: i64, id: i64, reason: &str, actor_user_id: Option<i64>) -> laravel::Result<()> {
    Box::pin(db::transaction(async |_| {
        let row = lock_request(firm_id, id).await?;
        if is_terminal(&row.status) {
            return Ok(());
        }
        mark_failed_in_tx(firm_id, id, &row.status, reason, actor_user_id).await
    }))
    .await
}

async fn mark_failed_in_tx(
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

/// Cancels a pending or sent request. A sent request is cancelled locally only: the provider-side cancellation is a
/// known gap (see the PR body).
pub async fn cancel(firm_id: i64, actor_user_id: i64, id: i64, expected_revision: i64) -> laravel::Result<()> {
    Box::pin(db::transaction(async |_| {
        let row = lock_request(firm_id, id).await?;
        check_revision(&row, expected_revision)?;
        // A `sending` request is cancellable only once it is stale: a crash between the claim and the provider call
        // leaves it there, and a live send still owns it for a few minutes.
        let stale_sending = row.status == STATUS_SENDING
            && query!(
                "SELECT updated_at < now() - make_interval(mins => {STALE_SENDING_MINUTES})
                    FROM signature_requests WHERE firm_id = {firm_id} AND id = {id}"
            )
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
        if row.status != STATUS_PENDING && row.status != STATUS_SENT && !stale_sending {
            return Err(conflict("Esta solicitação já foi encerrada."));
        }
        let cancelled = STATUS_CANCELLED;
        query!(
            "UPDATE signature_requests SET status = {cancelled}, cancelled_by_user_id = {actor_user_id},
                    cancelled_at = now(), revision = revision + 1, updated_at = now()
                WHERE firm_id = {firm_id} AND id = {id}"
        )
        .update()
        .await?;
        log_event(
            firm_id,
            id,
            "cancelada",
            Some(&row.status),
            Some(cancelled),
            Some(actor_user_id),
        )
        .await?;
        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            "signature.cancelled",
            Some(SUBJECT_TYPE),
            Some(id),
            json!({ "from_status": row.status }),
        )
        .await?;
        Ok(())
    }))
    .await
}

/// Asks the provider for the current state of a sent request and applies it. Idempotent: a request that is no longer
/// `sent` is returned unchanged. Used by the callback and by the manual "consultar" action.
pub async fn consult(firm_id: i64, id: i64, signer: &Arc<dyn Signer>) -> laravel::Result<String> {
    let row = read_request(firm_id, id).await?;
    if row.status != STATUS_SENT {
        return Ok(row.status);
    }
    let Some(provider_ref) = row.provider_ref.clone() else {
        return Ok(row.status);
    };

    match signer.fetch(&provider_ref).await? {
        ProviderState::Pending => Ok(STATUS_SENT.to_string()),
        ProviderState::Refused => finalize_refused(firm_id, id).await,
        ProviderState::Signed(bytes) => finalize_signed(firm_id, id, bytes).await,
    }
}

async fn finalize_refused(firm_id: i64, id: i64) -> laravel::Result<String> {
    Box::pin(db::transaction(async |_| {
        let row = lock_request(firm_id, id).await?;
        if row.status != STATUS_SENT {
            return Ok(row.status);
        }
        let refused = STATUS_REFUSED;
        query!(
            "UPDATE signature_requests SET status = {refused}, revision = revision + 1, updated_at = now()
                WHERE firm_id = {firm_id} AND id = {id}"
        )
        .update()
        .await?;
        log_event(firm_id, id, "recusada", Some(STATUS_SENT), Some(refused), None).await?;
        Ok(refused.to_string())
    }))
    .await
}

enum SignedOutcome {
    Attached { document_id: i64 },
    Unchanged(String),
}

/// Attaches the signed PDF as a NEW Vault version and moves the document to `assinado`. The bytes are stored before
/// the transaction and discarded if it does not commit. If the document changed while signing, nothing is attached
/// and the request becomes `failed`.
async fn finalize_signed(firm_id: i64, id: i64, bytes: Vec<u8>) -> laravel::Result<String> {
    let pre = read_request(firm_id, id).await?;
    if pre.status != STATUS_SENT {
        return Ok(pre.status);
    }
    let Some(document_id) = pre.vault_document_id else {
        mark_failed(firm_id, id, "documento_removido", None).await?;
        return Ok(STATUS_FAILED.to_string());
    };
    if vault::sniff_mime(&bytes) != Some(PDF_MIME) {
        mark_failed(firm_id, id, "arquivo_invalido", None).await?;
        return Ok(STATUS_FAILED.to_string());
    }
    let signed_sha = sha256_hex(&bytes);
    let prepared = vault::prepare_version_bytes(firm_id, document_id, PDF_MIME, bytes).await?;

    let outcome = Box::pin(db::transaction(async |_| {
        let row = lock_request(firm_id, id).await?;
        if row.status != STATUS_SENT {
            return Ok(SignedOutcome::Unchanged(row.status));
        }
        let Some(doc) = lock_document(firm_id, document_id).await? else {
            mark_failed_in_tx(firm_id, id, &row.status, "documento_removido", None).await?;
            return Ok(SignedOutcome::Unchanged(STATUS_FAILED.to_string()));
        };
        let unchanged = doc.lifecycle_state == STATE_APROVADO
            && doc.current_version_number == row.vault_version_number
            && doc.sha256 == row.pre_sign_sha256
            && document_is_sendable(&doc).await?;
        if !unchanged {
            mark_failed_in_tx(firm_id, id, &row.status, "documento_alterado", None).await?;
            return Ok(SignedOutcome::Unchanged(STATUS_FAILED.to_string()));
        }

        let new_title = vault::rewrap_title_for_new_data_key(
            firm_id,
            document_id,
            &doc.data_key_encrypted,
            &doc.title_encrypted,
            &prepared.data_key_encrypted,
        )?;
        let next_version = doc.current_version_number + 1;
        let disk = prepared.disk.clone();
        let path = prepared.storage_path.clone();
        let key = prepared.data_key_encrypted.clone();
        let mime = prepared.mime_type.clone();
        let size = prepared.size_bytes;
        let sha = prepared.sha256.clone();
        let actor = row.sent_by_user_id;
        let version_id = query!(
            "INSERT INTO vault_document_versions (
                firm_id, document_id, version_number, disk, storage_path, data_key_encrypted,
                mime_type, size_bytes, sha256, uploaded_by_id, change_note_encrypted)
                VALUES ({firm_id}, {document_id}, {next_version}, {disk}, {path}, {key}, {mime}, {size}, {sha},
                        {actor}, NULL)
                RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;

        let disk = prepared.disk.clone();
        let path = prepared.storage_path.clone();
        let key = prepared.data_key_encrypted.clone();
        let mime = prepared.mime_type.clone();
        let size = prepared.size_bytes;
        let sha = prepared.sha256.clone();
        let signed_state = STATE_ASSINADO;
        query!(
            "UPDATE vault_documents
                SET title_encrypted = {new_title}, disk = {disk}, storage_path = {path}, data_key_encrypted = {key},
                    mime_type = {mime}, size_bytes = {size}, sha256 = {sha}, current_version_number = {next_version},
                    lifecycle_state = {signed_state}, transcript_encrypted = NULL, transcript_model = NULL,
                    transcribed_at = NULL, last_integrity_check_at = NULL, last_integrity_status = NULL,
                    revision = revision + 1, updated_at = now()
                WHERE firm_id = {firm_id} AND id = {document_id}"
        )
        .update()
        .await?;

        let from_state = doc.lifecycle_state.clone();
        let reason = laravel::crypt::encrypt_string(SIGNED_REASON)?;
        query!(
            "INSERT INTO vault_document_lifecycle_logs
                (firm_id, document_id, user_id, from_state, to_state, reason_encrypted, outside_platform_signed)
                VALUES ({firm_id}, {document_id}, {actor}, {from_state}, {signed_state}, {reason}, FALSE)"
        )
        .statement()
        .await?;

        let signed = STATUS_SIGNED;
        query!(
            "UPDATE signature_requests SET status = {signed}, signed_sha256 = {signed_sha},
                    signed_version_id = {version_id}, signed_at = now(), revision = revision + 1, updated_at = now()
                WHERE firm_id = {firm_id} AND id = {id}"
        )
        .update()
        .await?;
        query!(
            "UPDATE signature_signers SET status = 'signed', signed_at = now()
                WHERE firm_id = {firm_id} AND request_id = {id}"
        )
        .update()
        .await?;
        log_event(firm_id, id, "assinada", Some(STATUS_SENT), Some(signed), None).await?;
        record_activity(
            Some(firm_id),
            None,
            "signature.signed",
            Some(SUBJECT_TYPE),
            Some(id),
            json!({ "document_id": document_id, "version_id": version_id }),
        )
        .await?;
        Ok(SignedOutcome::Attached { document_id })
    }))
    .await;

    match outcome {
        Ok(SignedOutcome::Attached { document_id }) => {
            vault::dispatch_rag_index(firm_id, document_id).await;
            Ok(STATUS_SIGNED.to_string())
        }
        Ok(SignedOutcome::Unchanged(status)) => {
            let _ = vault::discard_object(&prepared.storage_path).await;
            Ok(status)
        }
        Err(err) => {
            let _ = vault::discard_object(&prepared.storage_path).await;
            Err(err)
        }
    }
}

/// The callback. The provider reference finds the request; the per-request secret must match its stored hash, in
/// constant time. Unknown references and wrong secrets both return the same 404, so probing reveals nothing.
pub async fn handle_callback(provider_ref: &str, secret: &str, signer: &Arc<dyn Signer>) -> laravel::Result<()> {
    let found =
        query!("SELECT id, firm_id, callback_token_sha256 FROM signature_requests WHERE provider_ref = {provider_ref}")
            .select_as::<(i64, i64, Option<String>)>()
            .await?
            .into_iter()
            .next();
    let Some((id, firm_id, stored)) = found else {
        return Err(laravel::abort(404));
    };
    let presented = sha256_hex(secret.as_bytes());
    let matches = stored
        .as_deref()
        .is_some_and(|stored| bool::from(stored.as_bytes().ct_eq(presented.as_bytes())));
    if !matches {
        return Err(laravel::abort(404));
    }
    consult(firm_id, id, signer).await?;
    Ok(())
}

/// Member removal (ADR 0067 pattern): actor references become pseudonyms in the trail. Runs inside `with_erasure`.
pub async fn pseudonymize_member_in(firm_id: i64, user_id: i64, pseudonym: &str) -> laravel::Result<()> {
    query!(
        "UPDATE signature_requests SET created_by_user_id = NULL, updated_at = now()
            WHERE firm_id = {firm_id} AND created_by_user_id = {user_id}"
    )
    .update()
    .await?;
    query!(
        "UPDATE signature_requests SET sent_by_user_id = NULL, updated_at = now()
            WHERE firm_id = {firm_id} AND sent_by_user_id = {user_id}"
    )
    .update()
    .await?;
    query!(
        "UPDATE signature_requests SET cancelled_by_user_id = NULL, updated_at = now()
            WHERE firm_id = {firm_id} AND cancelled_by_user_id = {user_id}"
    )
    .update()
    .await?;
    query!(
        "UPDATE signature_events SET actor_user_id = NULL, actor_pseudonym = {pseudonym}
            WHERE firm_id = {firm_id} AND actor_user_id = {user_id}"
    )
    .update()
    .await?;
    Ok(())
}

/// Erasure of the Vault document: the request keeps its status and hash, and loses the link to the document.
pub async fn scrub_document_in(tx: &mut AnyTransaction<'_>, firm_id: i64, document_id: i64) -> laravel::Result<()> {
    tx.query(
        "UPDATE signature_requests SET vault_document_id = NULL, updated_at = now()
            WHERE firm_id = $1 AND vault_document_id = $2",
    )
    .bind(firm_id)
    .bind(document_id)
    .update()
    .await?;
    Ok(())
}

/// Erasure of a contact: signer names and e-mails are scrubbed and the link is cut.
pub async fn scrub_contact_in(tx: &mut AnyTransaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let scrubbed = laravel::crypt::encrypt_string(SCRUBBED)?;
    tx.query(
        "UPDATE signature_signers SET name_encrypted = $3, email_encrypted = $3, contact_id = NULL, pii_scrubbed_at = COALESCE(pii_scrubbed_at, now())
            WHERE firm_id = $1 AND contact_id = $2",
    )
    .bind(firm_id)
    .bind(contact_id)
    .bind(scrubbed)
    .update()
    .await?;
    Ok(())
}

/// Contact merge: the signers of the source contact follow the target.
pub async fn merge_contact_in(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    source_id: i64,
    target_id: i64,
) -> laravel::Result<()> {
    tx.query("UPDATE signature_signers SET contact_id = $3 WHERE firm_id = $1 AND contact_id = $2")
        .bind(firm_id)
        .bind(source_id)
        .bind(target_id)
        .update()
        .await?;
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct ExportedSignature {
    pub request_status: String,
    pub signer_status: String,
    pub signed_at: Option<String>,
}

/// LGPD export (ADR 0064): the signature records that name this contact. Document content is never included.
pub async fn export_for_contact(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedSignature>> {
    let rows = query!(
        "SELECT request.status AS request_status, signer.status AS signer_status,
                to_char(signer.signed_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS signed_at
            FROM signature_signers AS signer
            JOIN signature_requests AS request ON request.firm_id = signer.firm_id AND request.id = signer.request_id
            WHERE signer.firm_id = {firm_id} AND signer.contact_id = {contact_id}
            ORDER BY request.id, signer.position"
    )
    .select_as::<ExportRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| ExportedSignature {
            request_status: row.request_status,
            signer_status: row.signer_status,
            signed_at: row.signed_at,
        })
        .collect())
}

/// `sealed:rotate-keys`: re-wraps signer names and e-mails sealed under the previous `APP_KEY` (ADR 0068).
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let mut changed = 0_u64;
        let rows = tx
            .query("SELECT firm_id, id, name_encrypted, email_encrypted FROM signature_signers ORDER BY firm_id, id FOR UPDATE")
            .select_as::<(i64, i64, Encrypted<String>, Encrypted<String>)>()
            .await?;
        for (firm_id, id, name, email) in rows {
            let name_new = if name.uses_previous_key() {
                Some(laravel::crypt::encrypt_string(name.as_str())?)
            } else {
                None
            };
            let email_new = if email.uses_previous_key() {
                Some(laravel::crypt::encrypt_string(email.as_str())?)
            } else {
                None
            };
            if name_new.is_none() && email_new.is_none() {
                continue;
            }
            changed += 1;
            tx.query(
                "UPDATE signature_signers
                    SET name_encrypted = COALESCE($3, name_encrypted), email_encrypted = COALESCE($4, email_encrypted)
                    WHERE firm_id = $1 AND id = $2",
            )
            .bind(firm_id)
            .bind(id)
            .bind(name_new)
            .bind(email_new)
            .update()
            .await?;
        }
        Ok(changed)
    })
    .await
}

/// Read model for the Assinaturas page: the request, its signers (decrypted for members with the permission only)
/// and its title when the document still exists and the viewer may see it.
pub struct RequestView {
    pub request: SignatureRequest,
    pub document_title: Option<String>,
    pub signers: Vec<SignerView>,
}

/// Requests whose document the viewer cannot see are left out entirely, as the Vault leaves them out.
pub async fn views_for(user: &User, firm_id: i64, can_manage: bool, limit: i64) -> laravel::Result<Vec<RequestView>> {
    let requests = SignatureRequest::query()
        .filter(SignatureRequest::firm_id.eq(firm_id))
        .order_by(SignatureRequest::id.desc())
        .limit(u64::try_from(limit).unwrap_or(200))
        .get()
        .await?;
    let mut out = Vec::with_capacity(requests.len());
    for request in requests {
        let document = match request.vault_document_id {
            Some(document_id) => {
                VaultDocument::query()
                    .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(document_id))
                    .first()
                    .await?
            }
            None => None,
        };
        let document_title = match &document {
            Some(doc) if doc.is_visible_to(user).await? => Some(vault::title(doc)?),
            Some(_) => continue,
            None => None,
        };
        let signers = if can_manage {
            signer_views(firm_id, request.id).await?
        } else {
            Vec::new()
        };
        out.push(RequestView {
            request,
            document_title,
            signers,
        });
    }
    Ok(out)
}

pub async fn signer_views(firm_id: i64, request_id: i64) -> laravel::Result<Vec<SignerView>> {
    let rows = query!(
        "SELECT position, name_encrypted, email_encrypted, status,
                to_char(signed_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS signed_at
            FROM signature_signers WHERE firm_id = {firm_id} AND request_id = {request_id} ORDER BY position"
    )
    .select_as::<SignerRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| SignerView {
            position: row.position,
            name: row.name_encrypted.as_str().to_string(),
            email: row.email_encrypted.as_str().to_string(),
            status: row.status,
            signed_at: row.signed_at,
        })
        .collect())
}

pub async fn events_for(firm_id: i64, request_id: i64) -> laravel::Result<Vec<EventView>> {
    let rows = query!(
        "SELECT event.action, event.from_status, event.to_status,
                COALESCE(users.name, event.actor_pseudonym) AS actor,
                to_char(event.created_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS created_at
            FROM signature_events AS event
            LEFT JOIN users ON users.id = event.actor_user_id
            WHERE event.firm_id = {firm_id} AND event.request_id = {request_id}
            ORDER BY event.id"
    )
    .select_as::<EventRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| EventView {
            action: row.action,
            from_status: row.from_status,
            to_status: row.to_status,
            actor: row.actor,
            created_at: row.created_at,
        })
        .collect())
}

/// Documents a member may pick: approved, PDF, normal confidentiality, not in a sealed case, and visible to them.
pub async fn eligible_documents(user: &User, firm_id: i64) -> laravel::Result<Vec<(i64, String)>> {
    let approved = STATE_APROVADO;
    let normal = LEVEL_NORMAL;
    let pdf = PDF_MIME;
    let ids = query!(
        "SELECT id FROM vault_documents
            WHERE firm_id = {firm_id} AND lifecycle_state = {approved} AND confidentiality_level = {normal}
                AND mime_type = {pdf} AND deleted_at IS NULL AND erased_at IS NULL
            ORDER BY id DESC LIMIT 200"
    )
    .select_as::<i64>()
    .await?;
    let mut out = Vec::new();
    for id in ids {
        let Some(doc) = VaultDocument::query()
            .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(id))
            .first()
            .await?
        else {
            continue;
        };
        if !doc.is_visible_to(user).await? {
            continue;
        }
        if let Some(case_id) = doc.legal_case_id
            && case_is_sealed(firm_id, case_id).await?
        {
            continue;
        }
        out.push((doc.id, vault::title(&doc)?));
    }
    Ok(out)
}

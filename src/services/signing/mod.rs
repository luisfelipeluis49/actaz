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

mod erasure;
mod lifecycle;
mod locks;
mod provider;
mod send;
mod views;

use laravel::db::FromRow;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::models::signature::MAX_SIGNERS;
use crate::support::lenient_encrypted::{LenientEncrypted, is_placeholder};

pub use fake::{FakeSigner, NoNetworkSigner, SentRecord};
pub use zapsign::ZapSignSigner;

pub const SUBJECT_TYPE: &str = "SignatureRequest";
pub const SIGNED_REASON: &str = "Assinatura eletrônica concluída pelo provedor (#67)";
const SCRUBBED: &str = "[removido]";
const PDF_MIME: &str = "application/pdf";
/// A request claimed for sending (`sending`) for longer than this is abandoned: its sender crashed before the provider call.
pub const STALE_SENDING_MINUTES: i32 = 15;

pub use erasure::{
    ExportedSignature, export_for_contact, merge_contact_in, pseudonymize_member_in, rotate_encrypted_fields,
    scrub_contact_in, scrub_document_in,
};
pub use lifecycle::{cancel, consult, handle_callback};
pub use locks::ensure_no_open_request_in;
pub use provider::{
    BoxFuture, OutboundDocument, OutboundSigner, ProviderState, Signer, SignerOverride, resolve_signer,
};
pub use send::{create, send, sweep_stale_sending};
pub use views::{RequestView, eligible_documents, events_for, signer_views, views_for};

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
    id: i64,
    position: i32,
    name_encrypted: LenientEncrypted<String>,
    email_encrypted: LenientEncrypted<String>,
    status: String,
    signed_at: Option<String>,
}

#[derive(FromRow)]
struct SignerSecrets {
    id: i64,
    name_encrypted: LenientEncrypted<String>,
    email_encrypted: LenientEncrypted<String>,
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
        if is_placeholder(name) {
            return Err(invalid(
                "signers",
                "O nome de um signatário é o aviso de um texto ilegível. Digite o nome da pessoa.",
            ));
        }
        if !valid_email(signer.email.trim()) {
            return Err(invalid("signers", "Informe um e-mail válido para cada signatário."));
        }
    }
    Ok(())
}

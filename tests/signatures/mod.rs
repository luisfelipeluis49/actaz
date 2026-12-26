//! Electronic signatures (#67, ADR 0068): the send pin, the confidentiality gate, the one-way state machine, the callback
//! secret, the attached signed version, erasure / merge / LGPD export / member-removal coverage and the HTTP surface.
//! No network: every provider call goes through `FakeSigner`.

use std::sync::Arc;

use app::models::{Firm, SignatureRequest, User, VaultDocument};
use app::services::signing::{self, FakeSigner, NewSigner, Signer};
use app::services::vault::{self, NewDocument};
use laravel::db;

mod callback;
mod send;
mod state;
mod unreadable;

const PDF: &[u8] = b"%PDF-1.7\nSignature source document\n%%EOF";
const PDF_SIGNED: &[u8] = b"%PDF-1.7\nSigned by the provider\n%%EOF";
const APP_URL: &str = "https://app.example.test";

struct Fixture {
    firm: Firm,
    admin: User,
    colaborador: User,
}

async fn user_by_email(email: &str) -> laravel::Result<User> {
    User::query().filter(User::email.eq(email)).first_or_fail().await
}

async fn fixture() -> laravel::Result<Fixture> {
    Ok(Fixture {
        firm: Firm::query()
            .filter(Firm::slug.eq("gammaro-goncalves"))
            .first_or_fail()
            .await?,
        admin: user_by_email("admin@gammarogoncalves.com.br").await?,
        colaborador: user_by_email("colaborador@gammarogoncalves.com.br").await?,
    })
}

/// A PDF stored in the Vault and moved to `aprovado`, the only state a signature request may start from.
async fn approved_pdf(firm_id: i64, admin_id: i64, title: &str, bytes: &[u8]) -> laravel::Result<VaultDocument> {
    let doc = vault::store_bytes(
        firm_id,
        NewDocument {
            title,
            kind: "contract",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(admin_id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        bytes.to_vec(),
    )
    .await?;
    db::query!("UPDATE vault_documents SET lifecycle_state = 'aprovado' WHERE firm_id = {firm_id} AND id = {doc.id}")
        .update()
        .await?;
    VaultDocument::find_or_fail(doc.id).await
}

fn signers() -> Vec<NewSigner<'static>> {
    vec![NewSigner {
        name: "Maria Silva",
        email: "maria.silva@example.com.br",
        contact_id: None,
    }]
}

async fn request(id: i64) -> laravel::Result<SignatureRequest> {
    SignatureRequest::find_or_fail(id).await
}

async fn provider_ref(id: i64) -> laravel::Result<String> {
    db::query!("SELECT provider_ref FROM signature_requests WHERE id = {id}")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(500))
}

fn secret_from(callback_url: &str) -> String {
    callback_url
        .split_once("secret=")
        .map(|(_, secret)| secret.to_string())
        .expect("callback carries the secret")
}

fn as_signer(fake: &Arc<FakeSigner>) -> Arc<dyn Signer> {
    fake.clone()
}

async fn send_pending(
    firm_id: i64,
    admin: &User,
    document: &VaultDocument,
    fake: &Arc<FakeSigner>,
) -> laravel::Result<i64> {
    let id = signing::create(firm_id, admin.id, document.id, &signers()).await?;
    let req = request(id).await?;
    signing::send(
        firm_id,
        admin.id,
        id,
        req.revision,
        &document.sha256,
        as_signer(fake),
        APP_URL,
    )
    .await?;
    Ok(id)
}

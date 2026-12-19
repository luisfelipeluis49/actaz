use std::sync::Arc;

use super::{
    APP_URL, Fixture, PDF, approved_pdf, as_signer, fixture, provider_ref, request, secret_from, send_pending, signers,
};
use app::config::filesystems::VAULT_DISK;
use app::models::{LegalCase, SignatureRequest};
use app::services::signing::{self, FakeSigner, SignerOverride, sha256_hex};
use laravel::db;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;

#[laravel::test]
async fn send_pins_the_reviewed_bytes_and_stores_only_a_hash_of_the_callback_secret(
    _: Application,
) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = approved_pdf(f.firm.id, f.admin.id, "Contrato de honorários", PDF).await?;
    let fake = FakeSigner::new();

    let id = send_pending(f.firm.id, &f.admin, &doc, &fake).await?;

    let req = request(id).await?;
    assert_eq!(req.status, "sent");
    assert_eq!(req.provider.as_deref(), Some("fake"));
    assert_eq!(req.pre_sign_sha256, sha256_hex(PDF));

    let sent = fake.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].pdf, PDF, "exactly the approved bytes leave ActaZ");
    assert_eq!(sent[0].signer_count, 1);
    assert!(
        !sent[0].external_ref.contains("Contrato"),
        "the title never reaches the provider"
    );
    let secret = secret_from(&sent[0].callback_url);

    // Only a hash of the secret is stored, and signer PII is sealed, not plaintext.
    let stored_hash = db::query!("SELECT callback_token_sha256 FROM signature_requests WHERE id = {id}")
        .scalar::<String>()
        .await?
        .expect("hash stored");
    assert_eq!(stored_hash, sha256_hex(secret.as_bytes()));
    let sealed_name = db::query!("SELECT name_encrypted FROM signature_signers WHERE request_id = {id}")
        .scalar::<String>()
        .await?
        .expect("signer row");
    assert_ne!(sealed_name, "Maria Silva");
    Ok(())
}

#[laravel::test]
async fn a_wrong_digest_or_a_stale_revision_sends_nothing(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = approved_pdf(f.firm.id, f.admin.id, "Procuração", PDF).await?;
    let fake = FakeSigner::new();
    let id = signing::create(f.firm.id, f.admin.id, doc.id, &signers()).await?;
    let req = request(id).await?;

    let wrong = signing::send(
        f.firm.id,
        f.admin.id,
        id,
        req.revision,
        "0".repeat(64).as_str(),
        as_signer(&fake),
        APP_URL,
    )
    .await;
    assert!(wrong.is_err(), "a digest that does not match is refused");

    let stale = signing::send(
        f.firm.id,
        f.admin.id,
        id,
        req.revision + 5,
        &doc.sha256,
        as_signer(&fake),
        APP_URL,
    )
    .await;
    assert!(stale.is_err(), "a stale tab is refused");

    assert_http_refusals(&app, &f, &fake, id, &req, &doc.sha256).await;

    assert!(fake.sent().is_empty());
    assert_eq!(request(id).await?.status, "pending");
    Ok(())
}

/// The same refusals, seen by the member over HTTP: a wrong digest is redirected back with an error, a stale
/// revision answers 409.
async fn assert_http_refusals(
    app: &Application,
    f: &Fixture,
    fake: &Arc<FakeSigner>,
    id: i64,
    req: &SignatureRequest,
    sha256: &str,
) {
    app.swap(SignerOverride(Some(as_signer(fake))));
    app.post(format!("/erp/juridico/assinaturas/{id}/envio"))
        .acting_as(&f.admin)
        .form([
            ("revision", req.revision.to_string()),
            ("confirmed_sha256", "0".repeat(64)),
        ])
        .await
        .assert_redirect();
    app.post(format!("/erp/juridico/assinaturas/{id}/envio"))
        .acting_as(&f.admin)
        .form([
            ("revision", (req.revision + 5).to_string()),
            ("confirmed_sha256", sha256.to_string()),
        ])
        .await
        .assert_status(409);
}

#[laravel::test]
async fn sigiloso_confidencial_and_sealed_case_documents_are_plain_not_found(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let sigiloso = approved_pdf(f.firm.id, f.admin.id, "Documento sigiloso", PDF).await?;
    db::query!("UPDATE vault_documents SET confidentiality_level = 'sigiloso' WHERE id = {sigiloso.id}")
        .update()
        .await?;
    let confidencial = approved_pdf(f.firm.id, f.admin.id, "Documento confidencial", PDF).await?;
    db::query!("UPDATE vault_documents SET confidentiality_level = 'confidencial' WHERE id = {confidencial.id}")
        .update()
        .await?;
    let sealed_case = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        title: "Processo em segredo de justiça",
        is_sealed: true,
    })
    .await?;
    let in_sealed_case = approved_pdf(f.firm.id, f.admin.id, "Documento do processo sigiloso", PDF).await?;
    db::query!("UPDATE vault_documents SET legal_case_id = {sealed_case.id} WHERE id = {in_sealed_case.id}")
        .update()
        .await?;

    for document in [&sigiloso, &confidencial, &in_sealed_case] {
        app.post("/erp/juridico/assinaturas")
            .acting_as(&f.admin)
            .form([
                ("vault_document_id", document.id.to_string()),
                ("signers", "Maria Silva | maria.silva@example.com.br".to_string()),
            ])
            .await
            .assert_status(404);
    }
    Ok(())
}

#[laravel::test]
async fn only_approved_pdfs_start_a_request_and_members_without_the_permission_are_refused(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = approved_pdf(f.firm.id, f.admin.id, "Contrato arquivado", PDF).await?;
    db::query!("UPDATE vault_documents SET lifecycle_state = 'arquivado' WHERE id = {doc.id}")
        .update()
        .await?;

    app.post("/erp/juridico/assinaturas")
        .acting_as(&f.admin)
        .form([
            ("vault_document_id", doc.id.to_string()),
            ("signers", "Maria Silva | maria.silva@example.com.br".to_string()),
        ])
        .await
        .assert_redirect();

    app.post("/erp/juridico/assinaturas")
        .acting_as(&f.colaborador)
        .form([
            ("vault_document_id", doc.id.to_string()),
            ("signers", "Maria Silva | maria.silva@example.com.br".to_string()),
        ])
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn a_forged_secret_and_an_unknown_reference_get_the_same_not_found(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = approved_pdf(f.firm.id, f.admin.id, "Contrato", PDF).await?;
    let fake = FakeSigner::new();
    let id = send_pending(f.firm.id, &f.admin, &doc, &fake).await?;
    let token = provider_ref(id).await?;
    app.swap(SignerOverride(Some(as_signer(&fake))));

    app.post(format!("/webhooks/assinaturas/zapsign?secret={}", "f".repeat(64)))
        .json(serde_json::json!({ "token": token }))
        .await
        .assert_status(404);
    app.post("/webhooks/assinaturas/zapsign?secret=whatever")
        .json(serde_json::json!({ "token": "no-such-reference" }))
        .await
        .assert_status(404);
    app.post("/webhooks/assinaturas/zapsign")
        .json(serde_json::json!({ "token": token }))
        .await
        .assert_status(404);

    assert_eq!(request(id).await?.status, "sent");
    Ok(())
}

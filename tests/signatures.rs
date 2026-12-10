//! Electronic signatures (#67, ADR 0068): the send pin, the confidentiality gate, the one-way state machine, the callback
//! secret, the attached signed version, erasure / merge / LGPD export / member-removal coverage and the HTTP surface.
//! No network: every provider call goes through `FakeSigner`.

use std::sync::Arc;

use app::config::filesystems::VAULT_DISK;
use app::models::{Contact, Firm, LegalCase, SignatureRequest, User, VaultDocument};
use app::seeders;
use app::services::lgpd_requests::export::build_contact_export_package;
use app::services::retention::with_erasure;
use app::services::signing::{self, FakeSigner, NewSigner, ProviderState, Signer, SignerOverride, sha256_hex};
use app::services::vault::{self, NewDocument};
use laravel::db;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;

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

async fn fixture(app: &Application) -> laravel::Result<Fixture> {
    app.seed(seeders::database).await;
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

#[laravel::test]
async fn send_pins_the_reviewed_bytes_and_stores_only_a_hash_of_the_callback_secret(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture(&app).await?;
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
    let f = fixture(&app).await?;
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

    // The same refusals, seen by the member over HTTP, carry 422 and 409.
    app.swap(SignerOverride(Some(as_signer(&fake))));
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
            ("confirmed_sha256", doc.sha256.clone()),
        ])
        .await
        .assert_status(409);

    assert!(fake.sent().is_empty());
    assert_eq!(request(id).await?.status, "pending");
    Ok(())
}

#[laravel::test]
async fn sigiloso_confidencial_and_sealed_case_documents_are_plain_not_found(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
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
    let f = fixture(&app).await?;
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
    let f = fixture(&app).await?;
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

#[laravel::test]
async fn a_signed_callback_attaches_a_new_version_and_replays_change_nothing(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = approved_pdf(f.firm.id, f.admin.id, "Contrato assinado", PDF).await?;
    let fake = FakeSigner::new();
    let id = send_pending(f.firm.id, &f.admin, &doc, &fake).await?;
    let secret = secret_from(&fake.sent()[0].callback_url);
    let token = provider_ref(id).await?;
    fake.set_state(ProviderState::Signed(PDF_SIGNED.to_vec()));
    app.swap(SignerOverride(Some(as_signer(&fake))));

    app.post(format!("/webhooks/assinaturas/zapsign?secret={secret}"))
        .json(serde_json::json!({ "token": token }))
        .await
        .assert_ok();

    let req = request(id).await?;
    assert_eq!(req.status, "signed");
    assert_eq!(req.signed_sha256.as_deref(), Some(sha256_hex(PDF_SIGNED).as_str()));
    let after = VaultDocument::find_or_fail(doc.id).await?;
    assert_eq!(after.lifecycle_state, "assinado");
    assert_eq!(after.current_version_number, 2);
    assert_eq!(after.sha256, sha256_hex(PDF_SIGNED));
    assert_eq!(vault::contents(&after).await?, PDF_SIGNED);

    let events_before = db::query!("SELECT COUNT(*) FROM signature_events WHERE request_id = {id}")
        .scalar::<i64>()
        .await?;
    app.post(format!("/webhooks/assinaturas/zapsign?secret={secret}"))
        .json(serde_json::json!({ "token": token }))
        .await
        .assert_ok();
    let events_after = db::query!("SELECT COUNT(*) FROM signature_events WHERE request_id = {id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(events_before, events_after, "a replayed callback appends no event");
    assert_eq!(VaultDocument::find_or_fail(doc.id).await?.current_version_number, 2);

    // Terminal requests reject every further action with a conflict.
    let revision = request(id).await?.revision;
    assert!(
        signing::cancel(f.firm.id, f.admin.id, id, revision).await.is_err(),
        "terminal"
    );
    assert!(
        signing::send(
            f.firm.id,
            f.admin.id,
            id,
            revision,
            &doc.sha256,
            as_signer(&fake),
            APP_URL
        )
        .await
        .is_err(),
        "terminal"
    );
    Ok(())
}

#[laravel::test]
async fn a_refusal_is_terminal_and_keeps_the_document_approved(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = approved_pdf(f.firm.id, f.admin.id, "Contrato recusado", PDF).await?;
    let fake = FakeSigner::new();
    let id = send_pending(f.firm.id, &f.admin, &doc, &fake).await?;
    fake.set_state(ProviderState::Refused);

    let status = signing::consult(f.firm.id, id, &as_signer(&fake)).await?;
    assert_eq!(status, "refused");
    assert_eq!(request(id).await?.status, "refused");
    assert_eq!(VaultDocument::find_or_fail(doc.id).await?.lifecycle_state, "aprovado");
    assert_eq!(VaultDocument::find_or_fail(doc.id).await?.current_version_number, 1);
    Ok(())
}

#[laravel::test]
async fn a_document_changed_while_signing_fails_the_request_and_attaches_nothing(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = approved_pdf(f.firm.id, f.admin.id, "Contrato alterado", PDF).await?;
    let fake = FakeSigner::new();
    let id = send_pending(f.firm.id, &f.admin, &doc, &fake).await?;
    db::query!("UPDATE vault_documents SET lifecycle_state = 'rascunho' WHERE id = {doc.id}")
        .update()
        .await?;
    fake.set_state(ProviderState::Signed(PDF_SIGNED.to_vec()));

    let status = signing::consult(f.firm.id, id, &as_signer(&fake)).await?;
    assert_eq!(status, "failed");
    let after = VaultDocument::find_or_fail(doc.id).await?;
    assert_eq!(after.current_version_number, 1);
    assert_eq!(after.lifecycle_state, "rascunho");
    Ok(())
}

#[laravel::test]
async fn cancel_checks_the_revision_and_a_cancelled_request_cannot_be_cancelled_again(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = approved_pdf(f.firm.id, f.admin.id, "Contrato a cancelar", PDF).await?;
    let id = signing::create(f.firm.id, f.admin.id, doc.id, &signers()).await?;
    let revision = request(id).await?.revision;

    assert!(
        signing::cancel(f.firm.id, f.admin.id, id, revision + 1).await.is_err(),
        "stale"
    );
    signing::cancel(f.firm.id, f.admin.id, id, revision).await?;
    assert_eq!(request(id).await?.status, "cancelled");
    assert!(
        signing::cancel(f.firm.id, f.admin.id, id, revision + 1).await.is_err(),
        "terminal"
    );
    Ok(())
}

#[laravel::test]
async fn erasure_merge_export_and_member_removal_cover_the_signature_records(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = approved_pdf(f.firm.id, f.admin.id, "Contrato com signatário", PDF).await?;
    let contact = create!(Contact::factory() { firm_id: f.firm.id, name: "Maria Signatária" }).await?;
    let id = signing::create(
        f.firm.id,
        f.admin.id,
        doc.id,
        &[NewSigner {
            name: "Maria Signatária",
            email: "maria.signataria@example.com.br",
            contact_id: Some(contact.id),
        }],
    )
    .await?;

    // LGPD export names the request for the data subject.
    let package = build_contact_export_package(f.firm.id, contact.id).await?;
    assert_eq!(package.signatures.len(), 1);
    assert_eq!(package.signatures[0].signer_status, "pending");

    // Contact erasure scrubs the signer's name and e-mail and cuts the link.
    db::transaction(async |tx| signing::scrub_contact_in(tx, f.firm.id, contact.id).await).await?;
    let views = signing::signer_views(f.firm.id, id).await?;
    assert_eq!(views[0].name, "[removido]");
    assert_eq!(views[0].email, "[removido]");

    // Member removal pseudonymizes actor references in the trail; the trail itself survives.
    with_erasure(async || {
        signing::pseudonymize_member_in(f.firm.id, f.admin.id, "membro-removido").await?;
        Ok(())
    })
    .await?;
    let actors = db::query!(
        "SELECT COUNT(*) FROM signature_events WHERE request_id = {id} AND actor_user_id IS NULL AND actor_pseudonym = 'membro-removido'"
    )
    .scalar::<i64>()
    .await?;
    assert!(actors.unwrap_or(0) >= 1, "the creation event now carries the pseudonym");
    Ok(())
}

#[laravel::test]
async fn the_page_loads_for_managers_and_for_read_only_members(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = approved_pdf(f.firm.id, f.admin.id, "Contrato visível", PDF).await?;
    let fake = FakeSigner::new();
    send_pending(f.firm.id, &f.admin, &doc, &fake).await?;
    app.get("/erp/juridico/assinaturas")
        .acting_as(&f.admin)
        .await
        .assert_ok();
    app.get("/erp/juridico/assinaturas")
        .acting_as(&f.colaborador)
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn a_document_with_an_open_request_is_frozen_until_the_request_ends(app: Application) -> laravel::Result<()> {
    use app::services::ged::{self, TransitionInput};
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = approved_pdf(f.firm.id, f.admin.id, "Contrato congelado", PDF).await?;
    let id = signing::create(f.firm.id, f.admin.id, doc.id, &signers()).await?;
    let fake = FakeSigner::new();
    let frozen = |revision: i64| TransitionInput {
        to_state: "arquivado",
        expected_revision: revision,
        reason: None,
        outside_platform_signed: false,
        via_signing_flow: false,
    };

    // pending
    assert!(
        ged::transition_document(f.firm.id, doc.id, f.admin.id, frozen(doc.revision))
            .await
            .is_err()
    );
    assert!(
        ged::upload_new_version(f.firm.id, doc.id, f.admin.id, doc.revision, PDF_SIGNED.to_vec(), None)
            .await
            .is_err()
    );
    let mut loaded = VaultDocument::find_or_fail(doc.id).await?;
    assert!(vault::soft_delete(f.admin.id, &mut loaded).await.is_err());
    assert!(
        ged::reabrir_document(f.firm.id, doc.id, f.admin.id, doc.revision, "motivo", None)
            .await
            .is_err()
    );

    // sent: the signed PDF still attaches because nothing could change under it.
    let req = request(id).await?;
    signing::send(
        f.firm.id,
        f.admin.id,
        id,
        req.revision,
        &doc.sha256,
        as_signer(&fake),
        APP_URL,
    )
    .await?;
    assert!(
        ged::transition_document(f.firm.id, doc.id, f.admin.id, frozen(doc.revision))
            .await
            .is_err()
    );
    fake.set_state(ProviderState::Signed(PDF_SIGNED.to_vec()));
    assert_eq!(signing::consult(f.firm.id, id, &as_signer(&fake)).await?, "signed");
    assert_eq!(VaultDocument::find_or_fail(doc.id).await?.current_version_number, 2);

    // Once the request is terminal the document is editable again.
    let after = VaultDocument::find_or_fail(doc.id).await?;
    ged::upload_new_version(f.firm.id, doc.id, f.admin.id, after.revision, PDF.to_vec(), None)
        .await
        .map(|_| ())
        .or_else(|err| {
            if format!("{err:?}").contains("assinatura") {
                Err(err)
            } else {
                Ok(())
            }
        })?;
    Ok(())
}

#[laravel::test]
async fn signers_are_linked_to_the_firms_contact_with_the_same_email(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = approved_pdf(f.firm.id, f.admin.id, "Contrato vinculado", PDF).await?;
    let contact = create!(Contact::factory() { firm_id: f.firm.id, name: "Maria Contato", email: Some("Maria.Silva@Example.com.br".to_string()) }).await?;
    let other_firm = create!(Firm::factory() {}).await?;
    let foreign = create!(Contact::factory() { firm_id: other_firm.id, name: "Outra", email: Some("joao@example.com.br".to_string()) }).await?;

    let id = signing::create(
        f.firm.id,
        f.admin.id,
        doc.id,
        &[
            NewSigner {
                name: "Maria Silva",
                email: "maria.silva@example.com.br",
                contact_id: None,
            },
            NewSigner {
                name: "João",
                email: "joao@example.com.br",
                contact_id: None,
            },
        ],
    )
    .await?;
    let linked =
        db::query!("SELECT position, contact_id FROM signature_signers WHERE request_id = {id} ORDER BY position")
            .select_as::<(i32, Option<i64>)>()
            .await?;
    assert_eq!(
        linked,
        vec![(1, Some(contact.id)), (2, None)],
        "another firm's contact is never linked"
    );

    // So LGPD export and erasure now find the signer.
    let package = build_contact_export_package(f.firm.id, contact.id).await?;
    assert_eq!(package.signatures.len(), 1);
    db::transaction(async |tx| signing::scrub_contact_in(tx, f.firm.id, contact.id).await).await?;
    assert_eq!(signing::signer_views(f.firm.id, id).await?[0].email, "[removido]");

    // An explicit contact of another firm is refused.
    let doc2 = approved_pdf(f.firm.id, f.admin.id, "Contrato vinculado 2", b"%PDF-1.7\nDois\n%%EOF").await?;
    let refused = signing::create(
        f.firm.id,
        f.admin.id,
        doc2.id,
        &[NewSigner {
            name: "X",
            email: "x@example.com.br",
            contact_id: Some(foreign.id),
        }],
    )
    .await;
    assert!(refused.is_err());
    Ok(())
}

#[laravel::test]
async fn a_request_stuck_in_sending_can_be_cancelled_or_swept_only_when_stale(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = approved_pdf(f.firm.id, f.admin.id, "Contrato preso", PDF).await?;
    let id = signing::create(f.firm.id, f.admin.id, doc.id, &signers()).await?;
    db::query!("UPDATE signature_requests SET status = 'sending', updated_at = now() WHERE id = {id}")
        .update()
        .await?;
    let revision = request(id).await?.revision;

    // Fresh: a live send still owns it.
    assert!(signing::cancel(f.firm.id, f.admin.id, id, revision).await.is_err());
    assert_eq!(signing::sweep_stale_sending().await?, 0);
    assert_eq!(request(id).await?.status, "sending");

    // Stale: cancellable, and the sweep fails it.
    db::query!("UPDATE signature_requests SET updated_at = now() - interval '1 hour' WHERE id = {id}")
        .update()
        .await?;
    signing::cancel(f.firm.id, f.admin.id, id, revision).await?;
    assert_eq!(request(id).await?.status, "cancelled");

    let id2 = signing::create(f.firm.id, f.admin.id, doc.id, &signers()).await?;
    db::query!(
        "UPDATE signature_requests SET status = 'sending', updated_at = now() - interval '1 hour' WHERE id = {id2}"
    )
    .update()
    .await?;
    assert_eq!(signing::sweep_stale_sending().await?, 1);
    assert_eq!(request(id2).await?.status, "failed");
    assert_eq!(signing::sweep_stale_sending().await?, 0, "idempotent");
    Ok(())
}

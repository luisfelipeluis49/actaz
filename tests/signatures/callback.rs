use std::sync::Arc;

use super::{
    APP_URL, Fixture, PDF, PDF_SIGNED, approved_pdf, as_signer, fixture, provider_ref, request, secret_from,
    send_pending, signers,
};
use app::config::filesystems::VAULT_DISK;
use app::models::{Contact, VaultDocument};
use app::services::lgpd_requests::export::build_contact_export_package;
use app::services::retention::with_erasure;
use app::services::signing::{self, FakeSigner, NewSigner, ProviderState, SignerOverride, sha256_hex};
use app::services::vault::{self};
use laravel::db;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;

#[laravel::test]
async fn a_signed_callback_attaches_a_new_version_and_replays_change_nothing(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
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
    assert_signed_version_attached(id, &doc).await?;

    assert_replay_appends_nothing(&app, &secret, &token, id, doc.id).await?;
    assert_terminal_rejects_actions(&f, &fake, id, &doc).await?;
    Ok(())
}

/// The signed callback made the request `signed` and attached the signed PDF as version 2 of the document.
async fn assert_signed_version_attached(id: i64, doc: &VaultDocument) -> laravel::Result<()> {
    let req = request(id).await?;
    assert_eq!(req.status, "signed");
    assert_eq!(req.signed_sha256.as_deref(), Some(sha256_hex(PDF_SIGNED).as_str()));
    let after = VaultDocument::find_or_fail(doc.id).await?;
    assert_eq!(after.lifecycle_state, "assinado");
    assert_eq!(after.current_version_number, 2);
    assert_eq!(after.sha256, sha256_hex(PDF_SIGNED));
    assert_eq!(vault::contents(&after).await?, PDF_SIGNED);
    Ok(())
}

/// Replaying the same callback appends no signature event and attaches no new version.
async fn assert_replay_appends_nothing(
    app: &Application,
    secret: &str,
    token: &str,
    id: i64,
    doc_id: i64,
) -> laravel::Result<()> {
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
    assert_eq!(VaultDocument::find_or_fail(doc_id).await?.current_version_number, 2);
    Ok(())
}

/// Terminal requests reject every further cancel or send with a conflict.
async fn assert_terminal_rejects_actions(
    f: &Fixture,
    fake: &Arc<FakeSigner>,
    id: i64,
    doc: &VaultDocument,
) -> laravel::Result<()> {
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
            as_signer(fake),
            APP_URL
        )
        .await
        .is_err(),
        "terminal"
    );
    Ok(())
}

#[laravel::test]
async fn a_refusal_is_terminal_and_keeps_the_document_approved(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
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
    _: Application,
) -> laravel::Result<()> {
    let f = fixture().await?;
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
    _: Application,
) -> laravel::Result<()> {
    let f = fixture().await?;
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
async fn erasure_merge_export_and_member_removal_cover_the_signature_records(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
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

    assert_member_removal_keeps_trail(&f, id).await?;
    Ok(())
}

/// Member removal pseudonymizes actor references in the trail; the trail itself survives.
async fn assert_member_removal_keeps_trail(f: &Fixture, id: i64) -> laravel::Result<()> {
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

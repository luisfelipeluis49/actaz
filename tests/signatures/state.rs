use super::{APP_URL, Fixture, PDF, PDF_SIGNED, approved_pdf, as_signer, fixture, request, send_pending, signers};
use std::sync::Arc;

use app::config::filesystems::VAULT_DISK;
use app::models::{Contact, Firm, VaultDocument};
use app::services::lgpd_requests::export::build_contact_export_package;
use app::services::signing::{self, FakeSigner, NewSigner, ProviderState};
use app::services::vault::{self};
use laravel::db;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_page_loads_for_managers_and_for_read_only_members(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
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
async fn a_document_with_an_open_request_is_frozen_until_the_request_ends(_: Application) -> laravel::Result<()> {
    use app::services::ged;
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = approved_pdf(f.firm.id, f.admin.id, "Contrato congelado", PDF).await?;
    let id = signing::create(f.firm.id, f.admin.id, doc.id, &signers()).await?;
    let fake = FakeSigner::new();

    // pending
    assert_frozen_while_pending(&f, &doc).await?;

    // sent: the signed PDF still attaches because nothing could change under it.
    assert_frozen_until_signed(&f, &doc, id, &fake).await?;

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

/// A pending request freezes the document: no transition, no new version, no removal, no reopening.
async fn assert_frozen_while_pending(f: &Fixture, doc: &VaultDocument) -> laravel::Result<()> {
    use app::services::ged::{self, TransitionInput};
    let frozen = |revision: i64| TransitionInput {
        to_state: "arquivado",
        expected_revision: revision,
        reason: None,
        outside_platform_signed: false,
        via_signing_flow: false,
    };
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
    Ok(())
}

/// Once sent the document is still frozen, and the signed PDF attaches as a new version.
async fn assert_frozen_until_signed(
    f: &Fixture,
    doc: &VaultDocument,
    id: i64,
    fake: &Arc<FakeSigner>,
) -> laravel::Result<()> {
    use app::services::ged::{self, TransitionInput};
    let frozen = |revision: i64| TransitionInput {
        to_state: "arquivado",
        expected_revision: revision,
        reason: None,
        outside_platform_signed: false,
        via_signing_flow: false,
    };
    let req = request(id).await?;
    signing::send(
        f.firm.id,
        f.admin.id,
        id,
        req.revision,
        &doc.sha256,
        as_signer(fake),
        APP_URL,
    )
    .await?;
    assert!(
        ged::transition_document(f.firm.id, doc.id, f.admin.id, frozen(doc.revision))
            .await
            .is_err()
    );
    fake.set_state(ProviderState::Signed(PDF_SIGNED.to_vec()));
    assert_eq!(signing::consult(f.firm.id, id, &as_signer(fake)).await?, "signed");
    assert_eq!(VaultDocument::find_or_fail(doc.id).await?.current_version_number, 2);
    Ok(())
}

#[laravel::test]
async fn signers_are_linked_to_the_firms_contact_with_the_same_email(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = approved_pdf(f.firm.id, f.admin.id, "Contrato vinculado", PDF).await?;
    let contact = create!(Contact::factory() { firm_id: f.firm.id, name: "Maria Contato", email: Some("Maria.Silva@Example.com.br".to_string()) }).await?;
    let other_firm = create!(Firm::factory() {}).await?;
    let foreign = create!(Contact::factory() { firm_id: other_firm.id, name: "Outra", email: Some("joao@example.com.br".to_string()) }).await?;

    let id = create_linked_signers(&f, &doc, contact.id).await?;

    // So LGPD export and erasure now find the signer.
    let package = build_contact_export_package(f.firm.id, contact.id).await?;
    assert_eq!(package.signatures.len(), 1);
    db::transaction(async |tx| signing::scrub_contact_in(tx, f.firm.id, contact.id).await).await?;
    assert_eq!(signing::signer_views(f.firm.id, id).await?[0].email, "[removido]");

    assert_foreign_contact_refused(&f, foreign.id).await?;
    Ok(())
}

/// A request with two signers: the one whose email matches the firm's contact is linked to it, the other is not.
async fn create_linked_signers(f: &Fixture, doc: &VaultDocument, contact_id: i64) -> laravel::Result<i64> {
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
        vec![(1, Some(contact_id)), (2, None)],
        "another firm's contact is never linked"
    );
    Ok(id)
}

/// An explicit contact of another firm is refused as a signer.
async fn assert_foreign_contact_refused(f: &Fixture, foreign_contact_id: i64) -> laravel::Result<()> {
    let doc2 = approved_pdf(f.firm.id, f.admin.id, "Contrato vinculado 2", b"%PDF-1.7\nDois\n%%EOF").await?;
    let refused = signing::create(
        f.firm.id,
        f.admin.id,
        doc2.id,
        &[NewSigner {
            name: "X",
            email: "x@example.com.br",
            contact_id: Some(foreign_contact_id),
        }],
    )
    .await;
    assert!(refused.is_err());
    Ok(())
}

#[laravel::test]
async fn a_request_stuck_in_sending_can_be_cancelled_or_swept_only_when_stale(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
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

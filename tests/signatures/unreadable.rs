//! One signer whose name or address no key opens (#519): the list stays, and no document goes out without them.

use super::*;
use crate::common::encrypted::{assert_opens, lose};
use app::config::filesystems::VAULT_DISK;
use laravel::storage;
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_requests_stay_and_the_lost_signer_is_not_skipped(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let fake = FakeSigner::new();
    let doc = approved_pdf(f.firm.id, f.admin.id, "Contrato", PDF).await?;
    let id = signing::create(f.firm.id, f.admin.id, doc.id, &signers()).await?;
    let signer = db::query!("SELECT id FROM signature_signers WHERE request_id = {id}")
        .scalar::<i64>()
        .await?
        .expect("signer");
    lose("signature_signers", "email_encrypted", signer).await?;

    assert_opens(&app, &f.admin, "/erp/juridico/assinaturas", "Maria Silva").await;
    let revision = request(id).await?.revision;
    let sent = signing::send(
        f.firm.id,
        f.admin.id,
        id,
        revision,
        &doc.sha256,
        as_signer(&fake),
        APP_URL,
    )
    .await;
    assert_eq!(sent.err().map(|error| error.status().as_u16()), Some(422));
    assert!(fake.sent().is_empty(), "no provider hears of it");
    Ok(())
}

use app::config::filesystems::VAULT_DISK;
use app::models::{LEVEL_SIGILOSO, LegalCase, VaultDocument, VaultDocumentVersion};
use app::services::vault::{self, NewDocument};
use laravel::db;
use laravel::http::client::Attachment;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::prelude::*;

use super::*;

/// A download is named after the document's title, with its accents (#519); a secret document keeps a neutral name.
#[laravel::test]
async fn a_download_takes_the_title_unless_the_document_is_secret(app: Application) -> laravel::Result<()> {
    let fixture = fixture().await?;
    let input = new_document("Procuração: João/Maria.pdf", fixture.admin.id);
    let id = vault::store_bytes(fixture.firm.id, input, PDF.to_vec()).await?.id;
    let path = format!("/erp/juridico/documentos/arquivos/{id}");

    app.get(&path)
        .acting_as(&fixture.admin)
        .await
        .assert_ok()
        .assert_download("Procuração João Maria.pdf");

    let mut document = VaultDocument::find_or_fail(id).await?;
    update!(document {
        confidentiality_level: LEVEL_SIGILOSO.to_string(),
    })
    .await?;
    app.get(&path)
        .acting_as(&fixture.admin)
        .await
        .assert_ok()
        .assert_download(&format!("documento-{id}.pdf"));
    Ok(())
}

#[laravel::test]
async fn a_document_of_a_sealed_case_keeps_a_neutral_name(app: Application) -> laravel::Result<()> {
    let fixture = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let mut legal_case = create!(LegalCase::factory() {
        firm_id: fixture.firm.id,
    })
    .await?;
    legal_case.seal(fixture.admin.id).await?;
    let input = NewDocument {
        legal_case_id: Some(legal_case.id),
        ..new_document("Laudo da parte", fixture.admin.id)
    };
    let id = vault::store_bytes(fixture.firm.id, input, PDF.to_vec()).await?.id;

    app.get(format!("/erp/juridico/documentos/arquivos/{id}"))
        .acting_as(&fixture.admin)
        .await
        .assert_ok()
        .assert_download(&format!("documento-{id}.pdf"));
    Ok(())
}

#[laravel::test]
async fn a_version_takes_the_title_and_its_number(app: Application) -> laravel::Result<()> {
    let fixture = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let input = new_document("Contrato de honorários", fixture.admin.id);
    let document = vault::store_bytes(fixture.firm.id, input, PDF.to_vec()).await?;
    let id = document.id;
    app.post(format!("/erp/juridico/documentos/{id}/versoes"))
        .acting_as(&fixture.admin)
        .form([("expected_revision", document.revision.to_string().as_str())])
        .attach(
            "file",
            Attachment::from_data(b"%PDF-1.7\nsecond\n%%EOF".to_vec(), "v2.pdf"),
        )
        .await
        .assert_status(302);
    let second = VaultDocumentVersion::query()
        .filter(VaultDocumentVersion::document_id.eq(id) & VaultDocumentVersion::version_number.eq(2))
        .first_or_fail()
        .await?;

    app.get(format!("/erp/juridico/documentos/{id}/versoes/{}", second.id))
        .acting_as(&fixture.admin)
        .await
        .assert_ok()
        .assert_download("Contrato de honorários-v2.pdf");
    Ok(())
}

/// WhatsApp gives pictures and voice messages no name; their stored title is the ID of the message (#519).
#[laravel::test]
async fn media_without_a_name_is_called_after_its_type_and_its_day(app: Application) -> laravel::Result<()> {
    let fixture = fixture().await?;
    let input = new_document("Anexo WhatsApp (wamid.HBgLNTUxMQ)", fixture.admin.id);
    let id = vault::store_bytes(fixture.firm.id, input, PDF.to_vec()).await?.id;
    db::query!("UPDATE vault_documents SET created_at = '2026-12-25T01:30:00Z' WHERE id = {id}")
        .update()
        .await?;
    let path = format!("/erp/juridico/documentos/arquivos/{id}");

    app.get(&path)
        .acting_as(&fixture.admin)
        .await
        .assert_ok()
        .assert_download("Arquivo do WhatsApp 24-12-2026 22h30.pdf");
    let typed = new_document("Anexo WhatsApp do contrato", fixture.admin.id);
    let typed = vault::store_bytes(fixture.firm.id, typed, PDF.to_vec()).await?.id;
    app.get(format!("/erp/juridico/documentos/arquivos/{typed}"))
        .acting_as(&fixture.admin)
        .await
        .assert_download("Anexo WhatsApp do contrato.pdf");

    let mut document = VaultDocument::find_or_fail(id).await?;
    update!(document {
        confidentiality_level: LEVEL_SIGILOSO.to_string(),
    })
    .await?;
    app.get(&path)
        .acting_as(&fixture.admin)
        .await
        .assert_download(&format!("documento-{id}.pdf"));
    Ok(())
}

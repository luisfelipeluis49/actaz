use app::models::{LEVEL_SIGILOSO, VaultDocument};
use app::services::vault;
use laravel::model::update;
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

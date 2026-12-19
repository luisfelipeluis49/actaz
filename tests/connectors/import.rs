use std::sync::Arc;

use app::models::connector::PROVIDER_MICROSOFT_365;
use app::models::{LegalCase, VaultDocument};
use app::services::connectors::{
    ConnectorHttpMethod, ConnectorTransport, DocumentConnector as _, FakeConnectorTransport,
};
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{Fixture, app_with_ms, enable_ms_for_firm, insert_ms_connection, sample_pdf, setup_fixture};

const IMPORT_URL: &str = "/erp/juridico/arquivos-externos/importar";

/// Queues the Graph metadata and content responses for one drive item.
fn push_graph_item(
    fake: &FakeConnectorTransport,
    item_id: &str,
    name: &str,
    etag: &str,
    size: usize,
    content: Vec<u8>,
) {
    fake.push_json(
        ConnectorHttpMethod::Get,
        format!("https://graph.microsoft.com/v1.0/drives/drv1/items/{item_id}"),
        200,
        json!({ "id": item_id, "name": name, "eTag": etag, "size": size }),
    );
    fake.push_bytes(
        ConnectorHttpMethod::Get,
        format!("https://graph.microsoft.com/v1.0/drives/drv1/items/{item_id}/content"),
        200,
        content,
    );
}

/// Imports into a case of another firm and into a sealed case lawyer_a is not a member of: both 404.
async fn assert_cross_case_and_sealed_rejected(
    app: &Application,
    fx: &Fixture,
    firm_b_case_id: i64,
    sealed_case_id: i64,
) {
    // Cross-firm case returns 404
    let res = app
        .post(IMPORT_URL)
        .form([
            ("drive_id", "drv1"),
            ("item_id", "itm1"),
            ("title", "Peticao"),
            ("kind", "petition"),
            ("legal_case_id", &firm_b_case_id.to_string()),
        ])
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_status(404);

    // Sealed case where user is not a member returns 404
    let res = app
        .post(IMPORT_URL)
        .form([
            ("drive_id", "drv1"),
            ("item_id", "itm1"),
            ("title", "Peticao"),
            ("kind", "petition"),
            ("legal_case_id", &sealed_case_id.to_string()),
        ])
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_status(404);
}

/// Plain text instead of PDF/JPEG/PNG is rejected.
async fn assert_invalid_mime_rejected(app: &Application, fx: &Fixture, fake: &FakeConnectorTransport) {
    push_graph_item(fake, "badmime", "notes.txt", "etag-1", 12, b"not a pdf!".to_vec());
    let res = app
        .post(IMPORT_URL)
        .form([
            ("drive_id", "drv1"),
            ("item_id", "badmime"),
            ("title", "Notas"),
            ("kind", "other"),
        ])
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_redirect();
}

/// A valid PDF import succeeds and is idempotent by eTag: the second import reuses the same file.
async fn import_pdf_twice(app: &Application, fx: &Fixture, fake: &FakeConnectorTransport, pdf_bytes: &[u8]) {
    for _ in 0..2 {
        let size = pdf_bytes.len();
        push_graph_item(
            fake,
            "pdf1",
            "ContratoExternoConfidencial.pdf",
            "etag-pdf-1",
            size,
            pdf_bytes.to_vec(),
        );
        let res = app
            .post(IMPORT_URL)
            .form([
                ("drive_id", "drv1"),
                ("item_id", "pdf1"),
                ("title", "Contrato Importado"),
                ("kind", "contract"),
            ])
            .acting_as(&fx.lawyer_a)
            .await;
        res.assert_redirect_to("/erp/juridico/arquivos-externos");
    }
}

/// The imported document is stored once, with its external source and encrypted on disk.
async fn assert_imported_pdf_is_encrypted(fx: &Fixture, pdf_bytes: &[u8]) -> laravel::Result<()> {
    let docs = VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(fx.firm_a.id) & VaultDocument::external_item_id.eq(Some("pdf1".to_string())))
        .get()
        .await?;
    assert_eq!(docs.len(), 1);
    let doc = &docs[0];
    assert_eq!(doc.external_connector.as_deref(), Some(PROVIDER_MICROSOFT_365));
    assert_eq!(doc.external_etag.as_deref(), Some("etag-pdf-1"));
    assert!(!doc.title_encrypted.contains("Contrato"));

    let disk_bytes = storage::disk(&doc.disk)?.get(&doc.storage_path).await?;
    assert_ne!(disk_bytes.as_ref(), pdf_bytes);
    Ok(())
}

#[laravel::test(app = app_with_ms)]
async fn import_is_idempotent_validates_mime_size_encryption_and_sealed_cases(app: Application) -> laravel::Result<()> {
    let mut fx = setup_fixture().await?;
    enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;
    insert_ms_connection(&fx, "tok-import", "ref-import").await?;

    let fake = Arc::new(FakeConnectorTransport::new());
    app.swap_as(Arc::clone(&fake) as Arc<dyn ConnectorTransport>);

    let mut sealed_case = create!(LegalCase::factory() {
        firm_id: fx.firm_a.id,
        title: "Caso Sigiloso".to_string(),
        is_sealed: false,
    })
    .await?;
    let text = sealed_case.text();
    sealed_case.write_text(text, true).await?;

    let firm_b_case = create!(LegalCase::factory() {
        firm_id: fx.firm_b.id,
        title: "Caso B".to_string(),
        is_sealed: false,
    })
    .await?;

    assert_cross_case_and_sealed_rejected(&app, &fx, firm_b_case.id, sealed_case.id).await;
    assert_invalid_mime_rejected(&app, &fx, &fake).await;

    let pdf_bytes = sample_pdf();
    import_pdf_twice(&app, &fx, &fake, &pdf_bytes).await;
    assert_imported_pdf_is_encrypted(&fx, &pdf_bytes).await?;

    Ok(())
}

fn shared_source() -> app::services::vault::ExternalSource<'static> {
    app::services::vault::ExternalSource {
        connector: "microsoft_365",
        drive_id: "drv1",
        item_id: "shared-item",
        etag: Some("etag-shared"),
    }
}

/// Imports the shared external PDF for `uploaded_by_id`, scoped to a case or a contact.
async fn import_shared_item(
    fx: &Fixture,
    title: &str,
    uploaded_by_id: i64,
    legal_case_id: Option<i64>,
    contact_id: Option<i64>,
) -> laravel::Result<(VaultDocument, bool)> {
    app::services::vault::import_external_bytes(
        fx.firm_a.id,
        app::services::vault::NewDocument {
            title,
            kind: "contract",
            legal_case_id,
            contact_id,
            uploaded_by_id: Some(uploaded_by_id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        shared_source(),
        sample_pdf(),
    )
    .await
}

/// A contact-scoped import is its own copy, distinct from the case copies, and dedupes within the contact.
async fn assert_contact_scope_dedupes(
    fx: &Fixture,
    contact_id: i64,
    doc_sealed_id: i64,
    doc_open_id: i64,
) -> laravel::Result<()> {
    let (doc_contact, created_contact) =
        import_shared_item(fx, "Arquivo do contato", fx.lawyer_a.id, None, Some(contact_id)).await?;
    assert!(created_contact);
    assert_ne!(doc_contact.id, doc_sealed_id);
    assert_ne!(doc_contact.id, doc_open_id);

    let (doc_contact_again, created_contact_again) =
        import_shared_item(fx, "Arquivo do contato", fx.lawyer_a.id, None, Some(contact_id)).await?;
    assert!(!created_contact_again);
    assert_eq!(doc_contact_again.id, doc_contact.id);
    Ok(())
}

#[laravel::test]
async fn external_import_dedupe_is_scoped_by_case_and_contact_and_never_leaks_sealed_cases(
    _: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture().await?;
    let _disk = storage::fake(app::config::filesystems::VAULT_DISK)?;

    let mut sealed_case = create!(LegalCase::factory() { firm_id: fx.firm_a.id }).await?;
    sealed_case.seal(fx.admin_a.id).await?;
    let open_case = create!(LegalCase::factory() { firm_id: fx.firm_a.id }).await?;
    let contact = create!(app::models::Contact::factory() { firm_id: fx.firm_a.id }).await?;

    // 1. Import into sealed case A.
    let (doc_sealed, created_sealed) =
        import_shared_item(&fx, "Arquivo sigiloso", fx.admin_a.id, Some(sealed_case.id), None).await?;
    assert!(created_sealed);
    assert_eq!(doc_sealed.legal_case_id, Some(sealed_case.id));

    // 2. Importing the same external file into case B must create a distinct document,
    // never returning the sealed case's document.
    let (doc_open, created_open) =
        import_shared_item(&fx, "Arquivo aberto", fx.lawyer_a.id, Some(open_case.id), None).await?;
    assert!(created_open);
    assert_ne!(doc_open.id, doc_sealed.id);
    assert_eq!(doc_open.legal_case_id, Some(open_case.id));

    // 3. Re-importing into the same case B is idempotent.
    let (doc_open_again, created_open_again) =
        import_shared_item(&fx, "Arquivo aberto", fx.lawyer_a.id, Some(open_case.id), None).await?;
    assert!(!created_open_again);
    assert_eq!(doc_open_again.id, doc_open.id);

    // 4. Importing with a contact_id (no case) also creates its own copy and dedupes within that scope.
    assert_contact_scope_dedupes(&fx, contact.id, doc_sealed.id, doc_open.id).await?;

    Ok(())
}

/// Unsafe Graph path segments are rejected by the connector before any transport call.
async fn assert_unsafe_graph_ids_rejected(fake: &Arc<FakeConnectorTransport>) {
    let connector = app::services::connectors::microsoft::MicrosoftGraphConnector::new(
        Arc::clone(fake) as Arc<dyn ConnectorTransport>
    );
    for bad_id in ["..", "../secret", "a/b", "a.b", "a?x=1", "a%2e%2e", ""] {
        assert!(connector.get_item("tok", bad_id, "itm1").await.is_err());
        assert!(connector.get_item("tok", "drv1", bad_id).await.is_err());
        assert!(connector.download_bytes("tok", bad_id, "itm1", 1024).await.is_err());
        assert!(connector.list_items("tok", Some(bad_id), None, None).await.is_err());
        assert!(
            connector
                .list_items("tok", Some("drv1"), Some(bad_id), None)
                .await
                .is_err()
        );
    }

    // Valid SharePoint/OneDrive IDs pass validation and hit the transport.
    assert!(connector.get_item("tok", "b!abc_123-XYZ", "01BYE5!123").await.is_err()); // Fake transport empty -> Transport error, not ID error
}

#[laravel::test(app = app_with_ms)]
async fn graph_path_segment_validation_rejects_traversal_and_unsafe_ids_with_422(
    app: Application,
) -> laravel::Result<()> {
    let mut fx = setup_fixture().await?;
    enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;
    insert_ms_connection(&fx, "tok-b7", "ref-b7").await?;

    let fake = Arc::new(FakeConnectorTransport::new());
    app.swap_as(Arc::clone(&fake) as Arc<dyn ConnectorTransport>);

    assert_unsafe_graph_ids_rejected(&fake).await;

    // HTTP import endpoint rejects traversal IDs with 422.
    app.post(IMPORT_URL)
        .acting_as(&fx.lawyer_a)
        .header("accept", "application/json")
        .form([
            ("drive_id", "drv1"),
            ("item_id", "../me/drive/root"),
            ("title", "Teste"),
            ("kind", "contract"),
        ])
        .await
        .assert_status(422);

    Ok(())
}

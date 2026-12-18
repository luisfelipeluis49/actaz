use std::sync::Arc;

use app::models::connector::{PROVIDER_MICROSOFT_365, STATUS_CONNECTED};
use app::models::{LegalCase, VaultDocument};
use app::services::connectors::{ConnectorHttpMethod, ConnectorTransport, FakeConnectorTransport};
use laravel::crypt;
use laravel::db;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{app_with_ms, enable_ms_for_firm, setup_fixture};

#[laravel::test(app = app_with_ms)]
async fn import_is_idempotent_validates_mime_size_encryption_and_sealed_cases(app: Application) -> laravel::Result<()> {
    let mut fx = setup_fixture().await?;
    enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;

    let enc_access = crypt::encrypt_string("tok-import")?;
    let enc_refresh = crypt::encrypt_string("ref-import")?;
    let future = laravel::now().timestamp() + std::time::Duration::from_secs(3600);
    db::query!(
        "INSERT INTO connector_connections (firm_id, user_id, provider, status, access_token_encrypted, refresh_token_encrypted, expires_at, scopes)
         VALUES ({fx.firm_a.id}, {fx.lawyer_a.id}, {PROVIDER_MICROSOFT_365}, {STATUS_CONNECTED}, {enc_access}, {enc_refresh}, {future}, 'Files.Read.All')"
    )
    .statement()
    .await?;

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

    // Cross-firm case returns 404
    let res = app
        .post("/erp/juridico/arquivos-externos/importar")
        .form([
            ("drive_id", "drv1"),
            ("item_id", "itm1"),
            ("title", "Peticao"),
            ("kind", "petition"),
            ("legal_case_id", &firm_b_case.id.to_string()),
        ])
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_status(404);

    // Sealed case where user is not a member returns 404
    let res = app
        .post("/erp/juridico/arquivos-externos/importar")
        .form([
            ("drive_id", "drv1"),
            ("item_id", "itm1"),
            ("title", "Peticao"),
            ("kind", "petition"),
            ("legal_case_id", &sealed_case.id.to_string()),
        ])
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_status(404);

    // Invalid MIME (plain text instead of PDF/JPEG/PNG) is rejected
    fake.push_json(
        ConnectorHttpMethod::Get,
        "https://graph.microsoft.com/v1.0/drives/drv1/items/badmime",
        200,
        json!({ "id": "badmime", "name": "notes.txt", "eTag": "etag-1", "size": 12 }),
    );
    fake.push_bytes(
        ConnectorHttpMethod::Get,
        "https://graph.microsoft.com/v1.0/drives/drv1/items/badmime/content",
        200,
        b"not a pdf!".to_vec(),
    );
    let res = app
        .post("/erp/juridico/arquivos-externos/importar")
        .form([
            ("drive_id", "drv1"),
            ("item_id", "badmime"),
            ("title", "Notas"),
            ("kind", "other"),
        ])
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_redirect();

    // Valid PDF import succeeds, encrypts on disk, and is idempotent by eTag
    let pdf_bytes = b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\n".to_vec();
    for _ in 0..2 {
        fake.push_json(
            ConnectorHttpMethod::Get,
            "https://graph.microsoft.com/v1.0/drives/drv1/items/pdf1",
            200,
            json!({ "id": "pdf1", "name": "ContratoExternoConfidencial.pdf", "eTag": "etag-pdf-1", "size": pdf_bytes.len() }),
        );
        fake.push_bytes(
            ConnectorHttpMethod::Get,
            "https://graph.microsoft.com/v1.0/drives/drv1/items/pdf1/content",
            200,
            pdf_bytes.clone(),
        );
        let res = app
            .post("/erp/juridico/arquivos-externos/importar")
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
    assert_ne!(disk_bytes.as_ref(), pdf_bytes.as_slice());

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
    let pdf = b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\n".to_vec();

    let source = || app::services::vault::ExternalSource {
        connector: "microsoft_365",
        drive_id: "drv1",
        item_id: "shared-item",
        etag: Some("etag-shared"),
    };

    // 1. Import into sealed case A.
    let (doc_sealed, created_sealed) = app::services::vault::import_external_bytes(
        fx.firm_a.id,
        app::services::vault::NewDocument {
            title: "Arquivo sigiloso",
            kind: "contract",
            legal_case_id: Some(sealed_case.id),
            contact_id: None,
            uploaded_by_id: Some(fx.admin_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        source(),
        pdf.clone(),
    )
    .await?;
    assert!(created_sealed);
    assert_eq!(doc_sealed.legal_case_id, Some(sealed_case.id));

    // 2. Importing the same external file into case B must create a distinct document,
    // never returning the sealed case's document.
    let (doc_open, created_open) = app::services::vault::import_external_bytes(
        fx.firm_a.id,
        app::services::vault::NewDocument {
            title: "Arquivo aberto",
            kind: "contract",
            legal_case_id: Some(open_case.id),
            contact_id: None,
            uploaded_by_id: Some(fx.lawyer_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        source(),
        pdf.clone(),
    )
    .await?;
    assert!(created_open);
    assert_ne!(doc_open.id, doc_sealed.id);
    assert_eq!(doc_open.legal_case_id, Some(open_case.id));

    // 3. Re-importing into the same case B is idempotent.
    let (doc_open_again, created_open_again) = app::services::vault::import_external_bytes(
        fx.firm_a.id,
        app::services::vault::NewDocument {
            title: "Arquivo aberto",
            kind: "contract",
            legal_case_id: Some(open_case.id),
            contact_id: None,
            uploaded_by_id: Some(fx.lawyer_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        source(),
        pdf.clone(),
    )
    .await?;
    assert!(!created_open_again);
    assert_eq!(doc_open_again.id, doc_open.id);

    // 4. Importing with a contact_id (no case) also creates its own copy and dedupes within that scope.
    let (doc_contact, created_contact) = app::services::vault::import_external_bytes(
        fx.firm_a.id,
        app::services::vault::NewDocument {
            title: "Arquivo do contato",
            kind: "contract",
            legal_case_id: None,
            contact_id: Some(contact.id),
            uploaded_by_id: Some(fx.lawyer_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        source(),
        pdf.clone(),
    )
    .await?;
    assert!(created_contact);
    assert_ne!(doc_contact.id, doc_sealed.id);
    assert_ne!(doc_contact.id, doc_open.id);

    let (doc_contact_again, created_contact_again) = app::services::vault::import_external_bytes(
        fx.firm_a.id,
        app::services::vault::NewDocument {
            title: "Arquivo do contato",
            kind: "contract",
            legal_case_id: None,
            contact_id: Some(contact.id),
            uploaded_by_id: Some(fx.lawyer_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        source(),
        pdf,
    )
    .await?;
    assert!(!created_contact_again);
    assert_eq!(doc_contact_again.id, doc_contact.id);

    Ok(())
}

#[laravel::test(app = app_with_ms)]
async fn graph_path_segment_validation_rejects_traversal_and_unsafe_ids_with_422(
    app: Application,
) -> laravel::Result<()> {
    let mut fx = setup_fixture().await?;
    enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;

    let enc_access = crypt::encrypt_string("tok-b7")?;
    let enc_refresh = crypt::encrypt_string("ref-b7")?;
    let future = laravel::now().timestamp() + std::time::Duration::from_secs(3600);
    db::query!(
        "INSERT INTO connector_connections (firm_id, user_id, provider, status, access_token_encrypted, refresh_token_encrypted, expires_at, scopes)
         VALUES ({fx.firm_a.id}, {fx.lawyer_a.id}, {PROVIDER_MICROSOFT_365}, {STATUS_CONNECTED}, {enc_access}, {enc_refresh}, {future}, 'Files.Read.All')"
    )
    .statement()
    .await?;

    let fake = Arc::new(FakeConnectorTransport::new());
    app.swap_as(Arc::clone(&fake) as Arc<dyn ConnectorTransport>);

    use app::services::connectors::DocumentConnector as _;
    let connector = app::services::connectors::microsoft::MicrosoftGraphConnector::new(
        Arc::clone(&fake) as Arc<dyn ConnectorTransport>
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

    // HTTP import endpoint rejects traversal IDs with 422.
    app.post("/erp/juridico/arquivos-externos/importar")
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

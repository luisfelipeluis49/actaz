use super::{PDF, fixture};
use crate::common::uploads::staged_uploads;
use app::config::filesystems::VAULT_DISK;
use app::models::{Contact, Deadline, LegalCase, VaultAccessLog, VaultDocument};
use app::services::vault::{self, NewDocument};
use laravel::db;
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use sha2::Digest;

#[laravel::test]
async fn secure_upload_csrf_rejects_before_framework_temp_staging(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let case = create!(LegalCase::factory() { firm_id: f.firm.id }).await?;
    let deadline = create!(Deadline::factory() {
        firm_id: f.firm.id,
        legal_case_id: case.id,
        title: "Prazo para teste CSRF",
    })
    .await?;

    let before = staged_uploads();
    app.post("/erp/juridico/documentos")
        .acting_as(&f.admin)
        .header("sec-fetch-site", "cross-site")
        .form([("title", "Documento"), ("kind", "other")])
        .attach("file", Attachment::from_data(PDF.to_vec(), "prova.pdf"))
        .await
        .assert_status(403)
        .assert_header("x-csrf-error", "token-mismatch");
    assert_eq!(staged_uploads(), before);

    app.post(format!("/erp/juridico/prazos/{}/protocolo", deadline.id))
        .acting_as(&f.admin)
        .header("sec-fetch-site", "")
        .form([("protocol_number", "PJE-TEST"), ("filed_at", "2026-01-10T10:30")])
        .attach("proof", Attachment::from_data(PDF.to_vec(), "prova.pdf"))
        .await
        .assert_status(403)
        .assert_header("x-csrf-error", "token-mismatch");
    assert_eq!(staged_uploads(), before);
    Ok(())
}

#[laravel::test]
async fn secure_upload_accepts_a_header_token_without_a_valid_fetch_site(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let token = "secure-upload-csrf-token";
    app.post("/erp/juridico/documentos")
        .acting_as(&f.admin)
        .with_session(serde_json::json!({ "_token": token }))
        .header("sec-fetch-site", "")
        .header("x-csrf-token", token)
        .form([("title", "Documento protegido"), ("kind", "other")])
        .attach("file", Attachment::from_data(PDF.to_vec(), "prova.pdf"))
        .await
        .assert_redirect();

    Ok(())
}

#[laravel::test]
async fn uploads_encrypt_files_and_log_access_without_leaking_plaintext(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let disk = storage::fake(VAULT_DISK)?;
    let contact = create!(Contact::factory() {
        firm_id: f.firm.id,
        contact_type: "client",
        name: "Cliente do Cofre",
    })
    .await?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        contact_id: Some(contact.id),
        title: "Caso vinculado",
    })
    .await?;

    app.post("/erp/juridico/documentos")
        .acting_as(&f.admin)
        .form([
            ("title", "Contrato reservado"),
            ("kind", "contract"),
            ("legal_case_id", &legal_case.id.to_string()),
            ("contact_id", &contact.id.to_string()),
        ])
        .attach("file", Attachment::from_data(PDF.to_vec(), "nome-cliente.pdf"))
        .await
        .assert_redirect();

    let document = VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(f.firm.id))
        .order_by(VaultDocument::id.desc())
        .first_or_fail()
        .await?;
    assert_eq!(document.kind, "contract");
    assert_eq!(document.legal_case_id, Some(legal_case.id));
    assert_eq!(document.contact_id, Some(contact.id));
    assert_eq!(document.size_bytes, PDF.len() as i64);
    assert_eq!(document.sha256, hex::encode(sha2::Sha256::digest(PDF)));
    assert_ne!(document.title_encrypted, "Contrato reservado");
    assert_eq!(vault::title(&document)?, "Contrato reservado");
    assert!(!document.storage_path.contains("nome-cliente"));

    let ciphertext = disk.get(&document.storage_path).await?;
    let ciphertext_text = String::from_utf8_lossy(&ciphertext);
    assert_ne!(ciphertext_text.as_bytes(), PDF);
    assert!(!ciphertext_text.contains("private vault document"));
    assert_eq!(vault::contents(&document).await?, PDF);

    let listing = app.get("/erp/juridico/documentos").acting_as(&f.admin).await;
    listing
        .assert_ok()
        .assert_header("cache-control", "private, no-store")
        .assert_inertia()
        .component("Erp/Law/Vault");
    assert!(listing.assert_inertia().page().encrypt_history);
    app.get(format!("/erp/juridico/documentos/arquivos/{}", document.id))
        .acting_as(&f.admin)
        .await
        .assert_ok()
        .assert_header("cache-control", "private, no-store")
        .assert_header("x-content-type-options", "nosniff");
    assert_eq!(
        VaultAccessLog::query()
            .filter(VaultAccessLog::firm_id.eq(f.firm.id) & VaultAccessLog::document_id.eq(document.id))
            .order_by(VaultAccessLog::id)
            .pluck(VaultAccessLog::action)
            .await?,
        vec!["upload".to_string(), "view".to_string(), "download".to_string()]
    );
    let log_id = VaultAccessLog::query()
        .filter(VaultAccessLog::firm_id.eq(f.firm.id) & VaultAccessLog::document_id.eq(document.id))
        .first_or_fail()
        .await?
        .id;
    assert!(
        db::query!("UPDATE vault_access_logs SET action='delete' WHERE id={log_id}")
            .update()
            .await
            .is_err()
    );

    app.delete(format!("/erp/juridico/documentos/{}", document.id))
        .acting_as(&f.admin)
        .await
        .assert_redirect();
    let deleted = VaultDocument::find_or_fail(document.id).await?;
    assert!(deleted.deleted_at.is_some());
    disk.assert_exists(&document.storage_path).await;
    app.get(format!("/erp/juridico/documentos/arquivos/{}", document.id))
        .acting_as(&f.admin)
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn download_maps_multimodal_mime_extensions_and_oversized_body_returns_413(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;

    for (bytes, declared, expected_ext) in [
        (b"RIFF\x24\x00\x00\x00WEBPVP8 ".as_slice(), Some("image/webp"), ".webp"),
        (
            b"ID3\x03\x00\x00\x00\x00\x00\x00".as_slice(),
            Some("audio/mpeg"),
            ".mp3",
        ),
        (
            b"OggS\x00\x02\x00\x00\x00\x00\x00\x00\x00\x00".as_slice(),
            Some("audio/ogg"),
            ".ogg",
        ),
        (
            b"\x00\x00\x00\x18ftypM4A \x00\x00\x00\x00M4A ".as_slice(),
            Some("audio/m4a"),
            ".m4a",
        ),
        (
            b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42".as_slice(),
            Some("video/mp4"),
            ".mp4",
        ),
        (
            b"\x1a\x45\xdf\xa3\x9f\x42\x86\x81\x01webm".as_slice(),
            Some("video/webm"),
            ".webm",
        ),
    ] {
        let doc = vault::store_attachment_bytes(
            f.firm.id,
            NewDocument {
                title: "Anexo multimodal",
                kind: "other",
                legal_case_id: None,
                contact_id: None,
                uploaded_by_id: Some(f.admin.id),
                retention_obligation: false,
                source_filing_proof_id: None,
                record_upload: true,
            },
            bytes.to_vec(),
            declared,
        )
        .await?;

        let response = app
            .get(format!("/erp/juridico/documentos/arquivos/{}", doc.id))
            .acting_as(&f.admin)
            .await;
        response.assert_status(200);
        let disposition = response
            .header("content-disposition")
            .expect("content-disposition header");
        assert!(
            disposition.contains(expected_ext),
            "expected {expected_ext} in {disposition}"
        );
    }

    // Exceeding secure_upload::parse's Limited cap (10 MiB + 1 MiB overhead) must return 413, not 400.
    let mut too_large = PDF.to_vec();
    too_large.resize(11 * 1024 * 1024 + 64 * 1024, b' ');
    app.post("/erp/juridico/documentos")
        .acting_as(&f.admin)
        .form([("title", "Gigante"), ("kind", "other")])
        .attach("file", Attachment::from_data(too_large, "gigante.pdf"))
        .await
        .assert_status(413);

    Ok(())
}

use app::config::filesystems::{FILING_PROOFS_DISK, VAULT_DISK};
use app::models::{
    Contact, Deadline, FilingProof, Firm, FirmUser, LegalCase, Profile, User, VaultAccessLog, VaultDocument,
};
use app::seeders;
use app::services::vault::{self, NewDocument};
use laravel::db;
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use sha2::Digest;

const PDF: &[u8] = b"%PDF-1.7\nprivate vault document\n%%EOF";

struct Fixture {
    firm: Firm,
    admin: User,
    collaborator: User,
    foreign_firm: Firm,
    foreign_admin: User,
}

async fn fixture(app: &Application) -> laravel::Result<Fixture> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user("admin@gammarogoncalves.com.br").await?;
    let collaborator = user("colaborador@gammarogoncalves.com.br").await?;
    let foreign_firm = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let foreign_admin = create!(User::factory() {
        name: "Admin Externo",
        email: "admin-vault@outro.com.br",
    })
    .await?;
    let profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    create!(FirmUser {
        firm_id: foreign_firm.id,
        user_id: foreign_admin.id,
        profile_id: profile.id,
        active: true,
    })
    .await?;
    Ok(Fixture {
        firm,
        admin,
        collaborator,
        foreign_firm,
        foreign_admin,
    })
}

async fn user(email: &str) -> laravel::Result<User> {
    User::query().filter(User::email.eq(email)).first_or_fail().await
}

fn new_document(title: &str, user_id: i64) -> NewDocument<'_> {
    NewDocument {
        title,
        kind: "other",
        legal_case_id: None,
        contact_id: None,
        uploaded_by_id: Some(user_id),
        source_filing_proof_id: None,
        record_upload: false,
    }
}

#[laravel::test]
async fn uploads_encrypt_files_and_log_access_without_leaking_plaintext(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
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
    assert_eq!(document.title_encrypted.as_str(), "Contrato reservado");
    assert!(!document.storage_path.contains("nome-cliente"));

    let ciphertext = disk.get(&document.storage_path).await?;
    let ciphertext_text = String::from_utf8_lossy(&ciphertext);
    assert_ne!(ciphertext_text.as_bytes(), PDF);
    assert!(!ciphertext_text.contains("private vault document"));
    assert_eq!(vault::contents(&document).await?, PDF);

    app.get("/erp/juridico/documentos")
        .acting_as(&f.admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Vault");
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
async fn hidden_case_documents_are_masked_and_direct_downloads_are_404(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let mut legal_case = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        title: "Título sigiloso da cliente",
    })
    .await?;
    legal_case.seal(f.admin.id).await?;
    let document = vault::store_bytes(
        f.firm.id,
        NewDocument {
            title: "Título sigiloso da cliente",
            kind: "evidence",
            legal_case_id: Some(legal_case.id),
            contact_id: None,
            uploaded_by_id: Some(f.admin.id),
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF.to_vec(),
    )
    .await?;

    let list = app.get("/erp/juridico/documentos").acting_as(&f.collaborator).await;
    list.assert_ok().assert_inertia().component("Erp/Law/Vault");
    assert!(list.text().contains("Processo restrito"));
    assert!(!list.text().contains("Título sigiloso da cliente"));
    list.assert_inertia()
        .equals("documents.0.kind", serde_json::Value::Null)
        .equals("documents.0.size_bytes", serde_json::Value::Null)
        .equals("documents.0.mime_type", serde_json::Value::Null)
        .equals("documents.0.sha256", serde_json::Value::Null)
        .equals("documents.0.uploaded_by", serde_json::Value::Null);
    app.get(format!("/erp/juridico/documentos/arquivos/{}", document.id))
        .acting_as(&f.collaborator)
        .await
        .assert_not_found();
    app.delete(format!("/erp/juridico/documentos/{}", document.id))
        .acting_as(&f.collaborator)
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn other_firms_documents_and_manage_only_actions_are_hidden(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let foreign = vault::store_bytes(
        f.foreign_firm.id,
        NewDocument {
            title: "Documento de outro escritório",
            kind: "other",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(f.foreign_admin.id),
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF.to_vec(),
    )
    .await?;
    app.get(format!("/erp/juridico/documentos/arquivos/{}", foreign.id))
        .acting_as(&f.admin)
        .await
        .assert_not_found();

    let own = vault::store_bytes(
        f.firm.id,
        NewDocument {
            title: "Documento interno",
            kind: "other",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(f.admin.id),
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF.to_vec(),
    )
    .await?;
    app.delete(format!("/erp/juridico/documentos/{}", own.id))
        .acting_as(&f.collaborator)
        .await
        .assert_status(403);
    Ok(())
}

#[laravel::test]
async fn upload_sniffs_content_and_enforces_the_ten_megabyte_limit(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    assert!(
        vault::store_bytes(
            f.firm.id,
            new_document("Arquivo inválido", f.admin.id),
            b"not a PDF".to_vec()
        )
        .await
        .is_err()
    );
    let oversized = [b"%PDF-1.7\n".as_slice(), &vec![b'x'; 10 * 1024 * 1024]].concat();
    assert!(
        vault::store_bytes(f.firm.id, new_document("Arquivo grande", f.admin.id), oversized)
            .await
            .is_err()
    );

    Ok(())
}

#[laravel::test]
async fn filing_proof_migration_is_resumable_and_verifies_plaintext_hash(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let source_disk = storage::fake(FILING_PROOFS_DISK)?;
    let target_disk = storage::fake(VAULT_DISK)?;
    let legal_case = create!(LegalCase::factory() { firm_id: f.firm.id }).await?;
    let deadline = create!(Deadline::factory() {
        firm_id: f.firm.id,
        legal_case_id: legal_case.id,
        title: "Prazo do Cofre",
    })
    .await?;
    let source_path = format!("firms/{}/deadlines/{}/legacy.pdf", f.firm.id, deadline.id);
    source_disk.put(&source_path, PDF.to_vec()).await?;
    let proof = create!(FilingProof {
        firm_id: f.firm.id,
        deadline_id: deadline.id,
        uploaded_by_id: Some(f.admin.id),
        protocol_number: "PROTOCOLO-123",
        filed_at: laravel::now().timestamp(),
        disk: FILING_PROOFS_DISK,
        storage_path: source_path.clone(),
        size: PDF.len() as i64,
        mime: "application/pdf",
        sha256: hex::encode(sha2::Sha256::digest(PDF)),
        is_encrypted: false,
    })
    .await?;

    app.command("vault:migrate-filing-proofs").await.assert_successful();
    let migrated = FilingProof::find_or_fail(proof.id).await?;
    assert_eq!(migrated.disk, VAULT_DISK);
    assert!(
        migrated
            .storage_path
            .starts_with(&format!("firms/{}/documents/", f.firm.id))
    );
    source_disk.assert_missing(&source_path).await;
    let document = vault::by_filing_proof(f.firm.id, proof.id).await?.expect("Vault link");
    assert_eq!(vault::contents(&document).await?, PDF);
    target_disk.assert_exists(&document.storage_path).await;

    app.command("vault:migrate-filing-proofs").await.assert_successful();
    let rerun = FilingProof::find_or_fail(proof.id).await?;
    assert_eq!(rerun.storage_path, migrated.storage_path);
    assert_eq!(vault::contents(&document).await?, PDF);

    let bad_source_path = format!("firms/{}/deadlines/{}/bad.pdf", f.firm.id, deadline.id);
    source_disk.put(&bad_source_path, PDF.to_vec()).await?;
    let bad_proof = create!(FilingProof {
        firm_id: f.firm.id,
        deadline_id: deadline.id,
        uploaded_by_id: Some(f.admin.id),
        protocol_number: "PROTOCOLO-456",
        filed_at: laravel::now().timestamp(),
        disk: FILING_PROOFS_DISK,
        storage_path: bad_source_path.clone(),
        size: PDF.len() as i64,
        mime: "application/pdf",
        sha256: "0".repeat(64),
        is_encrypted: false,
    })
    .await?;
    app.command("vault:migrate-filing-proofs").await.assert_failed();
    source_disk.assert_exists(&bad_source_path).await;
    assert!(vault::by_filing_proof(f.firm.id, bad_proof.id).await?.is_none());
    Ok(())
}

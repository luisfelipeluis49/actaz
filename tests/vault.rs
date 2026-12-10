use app::config::filesystems::{FILING_PROOFS_DISK, VAULT_DISK};
use app::models::filing_proof::NewFilingProof;
use app::models::{
    Contact, Deadline, FilingProof, Firm, FirmUser, LegalCase, Profile, SealedCaseView, User, VaultAccessLog,
    VaultDocument,
};
use app::seeders;
use app::services::vault::{self, NewDocument};
use laravel::db;
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use sha2::Digest;
use std::collections::BTreeSet;
use std::path::PathBuf;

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

fn staged_uploads() -> BTreeSet<PathBuf> {
    std::fs::read_dir(std::env::temp_dir())
        .expect("read temporary directory")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("laravel-upload-"))
        })
        .collect()
}

fn new_document(title: &str, user_id: i64) -> NewDocument<'_> {
    NewDocument {
        title,
        kind: "other",
        legal_case_id: None,
        contact_id: None,
        uploaded_by_id: Some(user_id),
        retention_obligation: false,
        source_filing_proof_id: None,
        record_upload: false,
    }
}

#[laravel::test]
async fn secure_upload_csrf_rejects_before_framework_temp_staging(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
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
    let f = fixture(&app).await?;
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
async fn sealed_case_views_are_logged_once_for_listing_and_successful_download_only(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let mut legal_case = create!(LegalCase::factory() { firm_id: f.firm.id }).await?;
    legal_case.seal(f.admin.id).await?;
    let document = vault::store_bytes(
        f.firm.id,
        NewDocument {
            title: "Documento do processo sigiloso",
            kind: "evidence",
            legal_case_id: Some(legal_case.id),
            contact_id: None,
            uploaded_by_id: Some(f.admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF.to_vec(),
    )
    .await?;

    app.get("/erp/juridico/documentos")
        .acting_as(&f.admin)
        .await
        .assert_ok();
    assert_eq!(
        SealedCaseView::query()
            .filter(SealedCaseView::firm_id.eq(f.firm.id) & SealedCaseView::legal_case_id.eq(legal_case.id))
            .count()
            .await?,
        1
    );
    app.get(format!("/erp/juridico/documentos/arquivos/{}", document.id))
        .acting_as(&f.admin)
        .await
        .assert_ok();
    assert_eq!(
        SealedCaseView::query()
            .filter(SealedCaseView::firm_id.eq(f.firm.id) & SealedCaseView::legal_case_id.eq(legal_case.id))
            .count()
            .await?,
        2
    );
    app.delete(format!("/erp/juridico/documentos/{}", document.id))
        .acting_as(&f.admin)
        .await
        .assert_redirect();
    assert_eq!(
        SealedCaseView::query()
            .filter(SealedCaseView::firm_id.eq(f.firm.id) & SealedCaseView::legal_case_id.eq(legal_case.id))
            .count()
            .await?,
        2
    );
    Ok(())
}

#[laravel::test]
async fn strictly_hidden_case_documents_are_filtered_before_limit_and_direct_actions_are_404(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let mut legal_case = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        title: "Título sigiloso da cliente",
    })
    .await?;
    legal_case.seal(f.admin.id).await?;
    let firm_id = f.firm.id;
    let case_id = legal_case.id;
    db::query!("UPDATE legal_cases SET strict_seal=TRUE WHERE firm_id={firm_id} AND id={case_id}")
        .update()
        .await?;
    for i in 0..100 {
        vault::store_bytes(
            f.firm.id,
            new_document(&format!("Documento visível {i}"), f.admin.id),
            PDF.to_vec(),
        )
        .await?;
    }
    let document = vault::store_bytes(
        f.firm.id,
        NewDocument {
            title: "Título sigiloso da cliente",
            kind: "evidence",
            legal_case_id: Some(legal_case.id),
            contact_id: None,
            uploaded_by_id: Some(f.admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF.to_vec(),
    )
    .await?;

    let list = app.get("/erp/juridico/documentos").acting_as(&f.collaborator).await;
    list.assert_ok().assert_inertia().component("Erp/Law/Vault");
    assert!(!list.text().contains("Processo restrito"));
    assert!(!list.text().contains("Título sigiloso da cliente"));
    let rows = list.assert_inertia().page().props["documents"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(rows.len(), 100);
    assert!(rows.iter().all(|row| row["id"] != document.id));
    let actions = VaultAccessLog::query()
        .filter(VaultAccessLog::firm_id.eq(f.firm.id) & VaultAccessLog::document_id.eq(document.id))
        .pluck(VaultAccessLog::action)
        .await?;
    assert!(actions.iter().all(|action| action != "view"));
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
            retention_obligation: false,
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
            retention_obligation: false,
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
async fn maximum_size_document_uses_a_compact_binary_ciphertext_and_round_trips(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let disk = storage::fake(VAULT_DISK)?;
    let mut bytes = vec![b'x'; vault::MAX_DOCUMENT_BYTES];
    bytes[..5].copy_from_slice(b"%PDF-");
    let document = vault::store_bytes(f.firm.id, new_document("Máximo válido", f.admin.id), bytes.clone()).await?;
    let ciphertext = disk.get_with_limit(&document.storage_path, 12 * 1024 * 1024).await?;
    assert!(ciphertext.starts_with(b"ACTAZVLT\x01"));
    assert!(ciphertext.len() < bytes.len() + 1024);
    assert_eq!(vault::contents(&document).await?, bytes);
    Ok(())
}

#[laravel::test]
async fn encrypted_fields_cannot_be_substituted_between_firms_or_documents(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let first = vault::store_bytes(f.firm.id, new_document("Documento original", f.admin.id), PDF.to_vec()).await?;
    let second = vault::store_bytes(f.firm.id, new_document("Documento distinto", f.admin.id), PDF.to_vec()).await?;

    let mut same_firm_swap = second.clone();
    same_firm_swap.title_encrypted.clone_from(&first.title_encrypted);
    same_firm_swap.data_key_encrypted.clone_from(&first.data_key_encrypted);
    same_firm_swap.storage_path.clone_from(&first.storage_path);
    same_firm_swap.sha256.clone_from(&first.sha256);
    same_firm_swap.size_bytes = first.size_bytes;
    same_firm_swap.mime_type.clone_from(&first.mime_type);
    assert!(vault::title(&same_firm_swap).is_err());
    assert!(vault::contents(&same_firm_swap).await.is_err());

    let mut cross_firm_swap = first.clone();
    cross_firm_swap.firm_id = f.foreign_firm.id;
    assert!(vault::title(&cross_firm_swap).is_err());
    assert!(vault::contents(&cross_firm_swap).await.is_err());
    Ok(())
}

#[laravel::test]
async fn eligible_case_erasure_destroys_vault_keys_and_preserves_id_only_access_logs(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let disk = storage::fake(VAULT_DISK)?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        title: "Caso de retenção concluída",
    })
    .await?;
    let firm_id = f.firm.id;
    let case_id = legal_case.id;
    db::query!(
        "UPDATE legal_cases SET status='closed',closed_on='2020-01-01' WHERE firm_id={firm_id} AND id={case_id}"
    )
    .update()
    .await?;
    let document = vault::store_bytes(
        f.firm.id,
        NewDocument {
            title: "Documento a eliminar",
            kind: "other",
            legal_case_id: Some(legal_case.id),
            contact_id: None,
            uploaded_by_id: Some(f.admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF.to_vec(),
    )
    .await?;

    let report = app::services::retention::purge_case(app::services::retention::today()?, &legal_case).await?;
    assert_eq!(report.vault_documents_erased, 1);
    disk.assert_missing(&document.storage_path).await;
    let erased = VaultDocument::find_or_fail(document.id).await?;
    assert!(erased.erased_at.is_some());
    assert!(erased.deleted_at.is_some());
    assert!(erased.title_encrypted.is_empty());
    assert!(erased.data_key_encrypted.is_empty());
    assert!(erased.legal_case_id.is_none());
    assert!(erased.contact_id.is_none());
    let logs = VaultAccessLog::query()
        .filter(VaultAccessLog::firm_id.eq(f.firm.id) & VaultAccessLog::document_id.eq(document.id))
        .pluck(VaultAccessLog::action)
        .await?;
    assert_eq!(logs, vec!["upload".to_string()]);
    Ok(())
}

#[laravel::test]
async fn filing_proof_erasure_is_a_safe_tombstone_and_finishes_pending_source_cleanup(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let vault_disk = storage::fake(VAULT_DISK)?;
    let source_disk = storage::fake(FILING_PROOFS_DISK)?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: f.firm.id,
        title: "Processo com comprovante eliminado",
    })
    .await?;
    let deadline = create!(Deadline::factory() {
        firm_id: f.firm.id,
        legal_case_id: legal_case.id,
        title: "Prazo com comprovante",
    })
    .await?;
    let proof = FilingProof::store(
        &deadline,
        &legal_case,
        &f.admin,
        NewFilingProof {
            bytes: PDF.to_vec(),
            protocol_number: "PROTOCOLO-RETENCAO".to_string(),
            filed_at: laravel::now().timestamp(),
        },
    )
    .await?;
    let document = vault::by_filing_proof(f.firm.id, proof.id).await?.expect("Vault link");
    let source_path = format!("firms/{}/deadlines/{}/pending-legacy.pdf", f.firm.id, deadline.id);
    source_disk.put(&source_path, PDF.to_vec()).await?;
    let source_disk_name = FILING_PROOFS_DISK;
    let proof_id = proof.id;
    let firm_id = f.firm.id;
    db::query!(
        "UPDATE filing_proofs SET source_cleanup_pending=TRUE,source_cleanup_disk={source_disk_name},
            source_cleanup_path={source_path} WHERE firm_id={firm_id} AND id={proof_id}"
    )
    .update()
    .await?;
    let case_id = legal_case.id;
    db::query!(
        "UPDATE legal_cases SET status='closed',closed_on='2020-01-01' WHERE firm_id={firm_id} AND id={case_id}"
    )
    .update()
    .await?;

    let report = app::services::retention::purge_case(app::services::retention::today()?, &legal_case).await?;
    assert_eq!(report.vault_documents_erased, 1);
    source_disk.assert_missing(&source_path).await;
    vault_disk.assert_missing(&document.storage_path).await;
    assert!(vault::by_filing_proof(f.firm.id, proof.id).await?.is_none());

    let erased = FilingProof::find_or_fail(proof.id).await?;
    assert!(erased.erased_at.is_some());
    assert_eq!(erased.protocol_number_text()?, "Documento eliminado");
    assert!(erased.return_reason_text()?.is_none());
    let error = erased.contents().await.expect_err("erased proof has no readable bytes");
    assert_eq!(error.status().as_u16(), 410);
    assert!(error.to_string().contains("Documento eliminado"));
    app.get(format!(
        "/erp/juridico/prazos/{}/comprovantes/{}",
        deadline.id, proof.id
    ))
    .acting_as(&f.admin)
    .await
    .assert_status(410);
    assert!(!app::console::vault::migrate_one(f.firm.id, proof.id).await?);
    assert_eq!(vault::rotate_encrypted_fields().await?, 0);
    Ok(())
}

#[laravel::test]
async fn migration_and_case_resealing_serialize_for_a_linked_legacy_proof(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let source_disk = storage::fake(FILING_PROOFS_DISK)?;
    let _target_disk = storage::fake(VAULT_DISK)?;
    let legal_case = create!(LegalCase::factory() { firm_id: f.firm.id }).await?;
    let deadline = create!(Deadline::factory() {
        firm_id: f.firm.id,
        legal_case_id: legal_case.id,
        title: "Prazo da prova em migração",
    })
    .await?;
    let source_path = format!("firms/{}/deadlines/{}/race.pdf", f.firm.id, deadline.id);
    source_disk.put(&source_path, PDF.to_vec()).await?;
    let proof = create!(FilingProof {
        firm_id: f.firm.id,
        deadline_id: deadline.id,
        uploaded_by_id: Some(f.admin.id),
        protocol_number: "PROTOCOLO-RACE",
        filed_at: laravel::now().timestamp(),
        disk: FILING_PROOFS_DISK,
        storage_path: source_path.clone(),
        size: PDF.len() as i64,
        mime: "application/pdf",
        sha256: hex::encode(sha2::Sha256::digest(PDF)),
        is_encrypted: false,
    })
    .await?;
    let document = vault::store_bytes(
        f.firm.id,
        NewDocument {
            title: "Comprovante de protocolo",
            kind: "receipt",
            legal_case_id: Some(legal_case.id),
            contact_id: None,
            uploaded_by_id: Some(f.admin.id),
            retention_obligation: true,
            source_filing_proof_id: Some(proof.id),
            record_upload: false,
        },
        PDF.to_vec(),
    )
    .await?;

    let firm_id = f.firm.id;
    let proof_id = proof.id;
    let mut case_for_reseal = LegalCase::find_or_fail(legal_case.id).await?;
    let (migration, reseal) = tokio::join!(
        app::console::vault::migrate_one(firm_id, proof_id),
        case_for_reseal.seal(f.admin.id),
    );
    migration?;
    reseal?;

    let resealed = FilingProof::find_or_fail(proof.id).await?;
    assert!(resealed.is_encrypted);
    assert!(!resealed.source_cleanup_pending);
    assert_eq!(resealed.disk, document.disk);
    assert_eq!(resealed.storage_path, document.storage_path);
    assert_eq!(resealed.protocol_number_text()?, "PROTOCOLO-RACE");
    assert_eq!(resealed.contents().await?, PDF);
    source_disk.assert_missing(&source_path).await;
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
    app.delete(format!("/erp/juridico/documentos/{}", document.id))
        .acting_as(&f.admin)
        .await
        .assert_invalid_messages(&[("document", "prazo legal de guarda")]);
    assert!(VaultDocument::find_or_fail(document.id).await?.deleted_at.is_none());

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

#[laravel::test]
async fn filing_proof_migration_recovers_after_link_commit_and_serializes_concurrent_runs(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let source_disk = storage::fake(FILING_PROOFS_DISK)?;
    let _target_disk = storage::fake(VAULT_DISK)?;
    let legal_case = create!(LegalCase::factory() { firm_id: f.firm.id }).await?;
    let deadline = create!(Deadline::factory() {
        firm_id: f.firm.id,
        legal_case_id: legal_case.id,
        title: "Migração concorrente",
    })
    .await?;

    let source_path = format!("firms/{}/deadlines/{}/pending.pdf", f.firm.id, deadline.id);
    source_disk.put(&source_path, PDF.to_vec()).await?;
    let proof = create!(FilingProof {
        firm_id: f.firm.id,
        deadline_id: deadline.id,
        uploaded_by_id: Some(f.admin.id),
        protocol_number: "PROTOCOLO-PENDENTE",
        filed_at: laravel::now().timestamp(),
        disk: FILING_PROOFS_DISK,
        storage_path: source_path.clone(),
        size: PDF.len() as i64,
        mime: "application/pdf",
        sha256: hex::encode(sha2::Sha256::digest(PDF)),
        is_encrypted: false,
    })
    .await?;

    // Simulate a process crash after the verified link and cleanup intent committed but before source deletion.
    let document_id = vault::reserve_document_id().await?;
    let prepared = vault::prepare_document(f.firm.id, document_id, "Comprovante de protocolo", PDF.to_vec()).await?;
    let input = NewDocument {
        title: "Comprovante de protocolo",
        kind: "receipt",
        legal_case_id: Some(legal_case.id),
        contact_id: legal_case.contact_id,
        uploaded_by_id: Some(f.admin.id),
        retention_obligation: true,
        source_filing_proof_id: Some(proof.id),
        record_upload: true,
    };
    db::transaction(async |tx| {
        vault::insert_prepared(tx, &prepared, &input, Some(proof.id)).await?;
        tx.query(
            "UPDATE filing_proofs SET disk=$1,storage_path=$2,source_cleanup_pending=TRUE,
                source_cleanup_disk=$3,source_cleanup_path=$4 WHERE firm_id=$5 AND id=$6",
        )
        .bind(VAULT_DISK)
        .bind(&prepared.storage_path)
        .bind(FILING_PROOFS_DISK)
        .bind(&source_path)
        .bind(f.firm.id)
        .bind(proof.id)
        .update()
        .await?;
        Ok(())
    })
    .await?;

    assert!(app::console::vault::migrate_one(f.firm.id, proof.id).await?);
    source_disk.assert_missing(&source_path).await;
    assert!(!FilingProof::find_or_fail(proof.id).await?.source_cleanup_pending);

    let concurrent_path = format!("firms/{}/deadlines/{}/concurrent.pdf", f.firm.id, deadline.id);
    source_disk.put(&concurrent_path, PDF.to_vec()).await?;
    let concurrent_proof = create!(FilingProof {
        firm_id: f.firm.id,
        deadline_id: deadline.id,
        uploaded_by_id: Some(f.admin.id),
        protocol_number: "PROTOCOLO-CONCORRENTE",
        filed_at: laravel::now().timestamp(),
        disk: FILING_PROOFS_DISK,
        storage_path: concurrent_path.clone(),
        size: PDF.len() as i64,
        mime: "application/pdf",
        sha256: hex::encode(sha2::Sha256::digest(PDF)),
        is_encrypted: false,
    })
    .await?;
    let (first, second) = tokio::join!(
        app::console::vault::migrate_one(f.firm.id, concurrent_proof.id),
        app::console::vault::migrate_one(f.firm.id, concurrent_proof.id),
    );
    assert!(first? || second?);
    source_disk.assert_missing(&concurrent_path).await;
    assert!(vault::by_filing_proof(f.firm.id, concurrent_proof.id).await?.is_some());
    Ok(())
}

#[laravel::test]
async fn download_maps_multimodal_mime_extensions_and_oversized_body_returns_413(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture(&app).await?;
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

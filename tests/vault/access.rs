use super::{PDF, fixture, new_document};
use app::config::filesystems::VAULT_DISK;
use app::models::{LegalCase, SealedCaseView, VaultAccessLog};
use app::services::vault::{self, NewDocument};
use laravel::db;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;

#[laravel::test]
async fn sealed_case_views_are_logged_once_for_listing_and_successful_download_only(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture().await?;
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
    let f = fixture().await?;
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
    let f = fixture().await?;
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

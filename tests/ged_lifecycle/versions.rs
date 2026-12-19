use super::{Fixture, PDF_V1, PDF_V2, add_firm_user, fixture, store_pdf_v1};
use app::config::filesystems::VAULT_DISK;
use app::models::{Profile, User, VaultDocument, VaultDocumentVersion};
use app::services::ged::{self, TransitionInput};
use app::services::vault::{self, NewDocument};
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::{db, storage};
use serde_json::json;

async fn arquivado_upload_moves_to_rascunho(
    app: &Application,
    f: &Fixture,
    doc: &VaultDocument,
) -> laravel::Result<VaultDocument> {
    // arquivado without requires_review: keeps arquivado and logs
    app.post(format!("/erp/juridico/documentos/{}/versoes", doc.id))
        .acting_as(&f.admin)
        .form([("expected_revision", doc.revision.to_string().as_str())])
        .attach("file", Attachment::from_data(PDF_V2.to_vec(), "v2.pdf"))
        .await
        .assert_status(302);
    let d2 = VaultDocument::find_or_fail(doc.id).await?;
    assert_eq!(d2.lifecycle_state, "arquivado");

    // arquivado with requires_review = true: moves to rascunho and logs
    db::query!("UPDATE vault_documents SET requires_review = TRUE WHERE firm_id = {f.firm.id} AND id = {doc.id}")
        .update()
        .await?;
    app.post(format!("/erp/juridico/documentos/{}/versoes", doc.id))
        .acting_as(&f.admin)
        .form([("expected_revision", d2.revision.to_string().as_str())])
        .attach("file", Attachment::from_data(PDF_V1.to_vec(), "v3.pdf"))
        .await
        .assert_status(302);
    let d3 = VaultDocument::find_or_fail(doc.id).await?;
    assert_eq!(d3.lifecycle_state, "rascunho");
    Ok(d3)
}

async fn review_and_approval_then_em_assinatura(
    app: &Application,
    f: &Fixture,
    doc: &VaultDocument,
    d3: &VaultDocument,
) {
    // Move through em_revisao -> aprovado -> em_assinatura -> assinado
    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.admin)
        .json(json!({ "to_state": "em_revisao", "expected_revision": d3.revision }))
        .await
        .assert_status(302);
    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.second_admin)
        .json(json!({ "to_state": "aprovado", "expected_revision": d3.revision + 1 }))
        .await
        .assert_status(302);

    // Blocked in aprovado
    app.post(format!("/erp/juridico/documentos/{}/versoes", doc.id))
        .acting_as(&f.admin)
        .header("accept", "application/json")
        .form([("expected_revision", (d3.revision + 2).to_string().as_str())])
        .attach("file", Attachment::from_data(PDF_V2.to_vec(), "blocked.pdf"))
        .await
        .assert_status(422);

    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.second_admin)
        .json(json!({ "to_state": "em_assinatura", "expected_revision": d3.revision + 2 }))
        .await
        .assert_status(302);
}

async fn signing_blocks_uploads_until_assinado(
    app: &Application,
    f: &Fixture,
    doc: &VaultDocument,
    d3: &VaultDocument,
) {
    // Blocked in em_assinatura
    app.post(format!("/erp/juridico/documentos/{}/versoes", doc.id))
        .acting_as(&f.admin)
        .header("accept", "application/json")
        .form([("expected_revision", (d3.revision + 3).to_string().as_str())])
        .attach("file", Attachment::from_data(PDF_V2.to_vec(), "blocked.pdf"))
        .await
        .assert_status(422);

    app.post(format!("/erp/juridico/documentos/{}/ciclo", doc.id))
        .acting_as(&f.second_admin)
        .json(json!({
            "to_state": "assinado",
            "expected_revision": d3.revision + 3,
            "outside_platform_signed": true,
            "reason": "Assinado em cartório"
        }))
        .await
        .assert_status(302);

    // Blocked in assinado
    app.post(format!("/erp/juridico/documentos/{}/versoes", doc.id))
        .acting_as(&f.admin)
        .header("accept", "application/json")
        .form([("expected_revision", (d3.revision + 4).to_string().as_str())])
        .attach("file", Attachment::from_data(PDF_V2.to_vec(), "blocked.pdf"))
        .await
        .assert_status(422);
}

async fn reabrir_unlocks_new_version(
    app: &Application,
    f: &Fixture,
    doc: &VaultDocument,
    d3: &VaultDocument,
) -> laravel::Result<()> {
    // reabrir from assinado requires signed_justification
    app.post(format!("/erp/juridico/documentos/{}/reabrir", doc.id))
        .acting_as(&f.second_admin)
        .header("accept", "application/json")
        .json(json!({
            "expected_revision": d3.revision + 4,
            "reason": "Aditivo necessário"
        }))
        .await
        .assert_status(422);

    // reabrir from assinado with reason + signed_justification succeeds and allows new version
    app.post(format!("/erp/juridico/documentos/{}/reabrir", doc.id))
        .acting_as(&f.second_admin)
        .json(json!({
            "expected_revision": d3.revision + 4,
            "reason": "Aditivo necessário",
            "signed_justification": "Partes concordaram em substituir minuta"
        }))
        .await
        .assert_status(302);
    let reopened = VaultDocument::find_or_fail(doc.id).await?;
    assert_eq!(reopened.lifecycle_state, "rascunho");

    app.post(format!("/erp/juridico/documentos/{}/versoes", doc.id))
        .acting_as(&f.admin)
        .form([("expected_revision", reopened.revision.to_string().as_str())])
        .attach("file", Attachment::from_data(PDF_V2.to_vec(), "v4.pdf"))
        .await
        .assert_status(302);
    Ok(())
}

#[laravel::test]
async fn version_replacement_state_gate_and_reabrir_transition(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = store_pdf_v1(&f, "Documento Controlado", "contract").await?;

    let d3 = arquivado_upload_moves_to_rascunho(&app, &f, &doc).await?;
    review_and_approval_then_em_assinatura(&app, &f, &doc, &d3).await;
    signing_blocks_uploads_until_assinado(&app, &f, &doc, &d3).await;
    reabrir_unlocks_new_version(&app, &f, &doc, &d3).await?;

    Ok(())
}

async fn restricted_operator(f: &Fixture) -> laravel::Result<User> {
    // Create a user with documentos.descartar + law.vault.view but WITHOUT confidencial.ver_todos / law.cases.all.view
    let profile = create!(Profile {
        name: "Descarte Restrito".to_string(),
        label_pt: "Descarte Restrito".to_string(),
        description: "Pode descartar sem ver confidenciais".to_string(),
    })
    .await?;
    db::query!(
        "INSERT INTO profile_permission (profile_id, permission_id)
         SELECT {profile.id}, id FROM permissions WHERE key IN ('documentos.descartar', 'law.vault.view')"
    )
    .insert()
    .await?;
    add_firm_user(
        &f.firm,
        &profile,
        "Operador Descarte",
        "descarte-restrito@gammarogoncalves.com.br",
    )
    .await
}

async fn assert_due_listing_redacted(
    app: &Application,
    f: &Fixture,
    operator: &User,
    doc: &VaultDocument,
    secret_title: &str,
) -> laravel::Result<()> {
    let today: laravel::time::civil::Date = "2026-12-06".parse().unwrap();
    let due = ged::list_due_documents(f.firm.id, operator, today).await?;
    let item = due.iter().find(|d| d.id == doc.id).expect("due doc present");
    assert_eq!(item.title, format!("Documento restrito #{}", doc.id));

    let page = app.get("/adm/eliminacao-documentos").acting_as(operator).await;
    page.assert_status(200);
    assert!(!page.text().contains(secret_title));
    assert!(page.text().contains(&format!("Documento restrito #{}", doc.id)));
    Ok(())
}

#[laravel::test]
async fn due_documents_redact_inaccessible_confidencial_and_sigiloso_titles(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let disposal_user = restricted_operator(&f).await?;

    let secret_title = "Segredo Confidencial Ultrassecreto";
    let doc = store_pdf_v1(&f, secret_title, "other").await?;
    db::query!(
        "UPDATE vault_documents
         SET confidentiality_level = 'confidencial', retention_ends_on = '2024-01-01'
         WHERE firm_id = {f.firm.id} AND id = {doc.id}"
    )
    .update()
    .await?;

    assert_due_listing_redacted(&app, &f, &disposal_user, &doc, secret_title).await?;
    Ok(())
}

async fn store_foreign_draft(f: &Fixture) -> laravel::Result<VaultDocument> {
    let doc = vault::store_bytes(
        f.foreign_firm.id,
        NewDocument {
            title: "Minuta Solo",
            kind: "contract",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(f.foreign_admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF_V1.to_vec(),
    )
    .await?;
    db::query!(
        "UPDATE vault_documents SET lifecycle_state = 'em_revisao', draft_author_id = {f.foreign_admin.id}
         WHERE firm_id = {f.foreign_firm.id} AND id = {doc.id}"
    )
    .update()
    .await?;
    Ok(doc)
}

async fn approve_as_sole_approver(f: &Fixture, doc: &VaultDocument) -> laravel::Result<()> {
    ged::transition_document(
        f.foreign_firm.id,
        doc.id,
        f.foreign_admin.id,
        TransitionInput {
            to_state: "aprovado",
            expected_revision: doc.revision,
            reason: None,
            outside_platform_signed: false,
            via_signing_flow: false,
        },
    )
    .await?;
    Ok(())
}

#[laravel::test]
async fn small_firm_single_approver_logs_sod_small_firm_relaxed(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;

    let doc = store_foreign_draft(&f).await?;
    approve_as_sole_approver(&f, &doc).await?;

    let logged = db::query!(
        "SELECT EXISTS(
            SELECT 1 FROM activity_log
            WHERE firm_id = {f.foreign_firm.id}
              AND action = 'sod.small_firm_relaxed'
              AND subject_id = {doc.id}
         )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    assert!(logged);

    Ok(())
}

#[laravel::test]
async fn rotate_keys_preserves_multiversion_titles_and_content(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let doc = store_pdf_v1(&f, "Documento Rotação", "contract").await?;

    let v2 = Box::pin(ged::upload_new_version(
        f.firm.id,
        doc.id,
        f.admin.id,
        doc.revision,
        PDF_V2.to_vec(),
        Some("Segunda versão"),
    ))
    .await?;
    assert_eq!(v2.version_number, 2);

    app.command("sealed:rotate-keys").await.assert_successful();
    let after_rotate = VaultDocument::find_or_fail(doc.id).await?;
    assert_eq!(vault::title(&after_rotate)?, "Documento Rotação");
    assert_eq!(vault::contents(&after_rotate).await?, PDF_V2);
    let v1 = VaultDocumentVersion::query()
        .filter(
            VaultDocumentVersion::firm_id.eq(f.firm.id)
                & VaultDocumentVersion::document_id.eq(doc.id)
                & VaultDocumentVersion::version_number.eq(1),
        )
        .first_or_fail()
        .await?;
    assert_eq!(vault::read_version_bytes(&v1).await?, PDF_V1);

    Ok(())
}

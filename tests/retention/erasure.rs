use super::{admin, case, firm, years_ago};
use app::models::VaultDocument;
use app::services::retention::{self};
use laravel::db;
use laravel::testing::prelude::*;

#[laravel::test]
async fn erasing_a_case_deletes_its_own_rag_chunks(_: Application) -> laravel::Result<()> {
    let firm = firm().await?;
    let expired_case = case(firm.id, "archived", Some(years_ago(6))).await?;
    let active_case = case(firm.id, "active", None).await?;

    let firm_id = firm.id;
    let expired_id = expired_case.id;
    let active_id = active_case.id;
    insert_case_chunk(firm_id, expired_id, &"a".repeat(64)).await?;
    insert_case_chunk(firm_id, active_id, &"b".repeat(64)).await?;

    retention::purge_case(retention::today()?, &expired_case).await?;

    assert_eq!(count_case_chunks(firm_id, expired_id).await?, 0);
    assert_eq!(count_case_chunks(firm_id, active_id).await?, 1);

    Ok(())
}

/// One encrypted, embedded chunk of a case, as the retrieval index stores it.
async fn insert_case_chunk(firm_id: i64, cid: i64, hash: &str) -> laravel::Result<()> {
    let encrypted = laravel::crypt::encrypt_string("Resumo confidencial do processo")?;
    let vec_literal = format!("[{}]", vec!["0.01"; 1536].join(","));
    db::query!(
        "INSERT INTO rag_chunks (firm_id, source_type, source_id, chunk_index, content_encrypted, content_hash, embedding_model, embedding_dimensions, embedding)
         VALUES ({firm_id}, 'legal_case', {cid}, 0, {encrypted}, {hash}, 'gemini-embedding-001', 1536, {vec_literal}::vector)"
    )
    .insert()
    .await?;
    Ok(())
}

async fn count_case_chunks(firm_id: i64, case_id: i64) -> laravel::Result<i64> {
    let count = db::query!(
        "SELECT COUNT(*) FROM rag_chunks WHERE firm_id = {firm_id} AND source_type = 'legal_case' AND source_id = {case_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    Ok(count)
}

#[laravel::test]
async fn erasing_a_case_clears_external_source_identifiers_on_vault_documents(_: Application) -> laravel::Result<()> {
    let firm = firm().await?;
    let admin = admin().await?;
    let _disk = laravel::storage::fake(app::config::filesystems::VAULT_DISK)?;
    let expired_case = case(firm.id, "archived", Some(years_ago(6))).await?;

    let (doc, created) = import_external_document(firm.id, admin.id, expired_case.id).await?;
    assert!(created);

    let report = retention::purge_case(retention::today()?, &expired_case).await?;
    assert_eq!(report.vault_documents_erased, 1);

    let after = VaultDocument::find_or_fail(doc.id).await?;
    assert!(after.erased_at.is_some());
    assert!(after.external_connector.is_none());
    assert!(after.external_drive_id.is_none());
    assert!(after.external_item_id.is_none());
    assert!(after.external_etag.is_none());

    Ok(())
}

/// A contract imported from Microsoft 365, linked to the case. Returns the document and whether it was created.
async fn import_external_document(firm_id: i64, admin_id: i64, case_id: i64) -> laravel::Result<(VaultDocument, bool)> {
    app::services::vault::import_external_bytes(
        firm_id,
        app::services::vault::NewDocument {
            title: "Contrato externo",
            kind: "contract",
            legal_case_id: Some(case_id),
            contact_id: None,
            uploaded_by_id: Some(admin_id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        app::services::vault::ExternalSource {
            connector: "microsoft_365",
            drive_id: "drv1",
            item_id: "itm1",
            etag: Some("etag1"),
        },
        b"%PDF-1.7\n%binary\n%%EOF".to_vec(),
    )
    .await
}

const PDF_BYTES: &[u8] = b"%PDF-1.7\n%binary\n%%EOF";

async fn case_document(
    firm_id: i64,
    admin_id: i64,
    case_id: i64,
    title: &str,
) -> laravel::Result<app::models::VaultDocument> {
    app::services::vault::store_bytes(
        firm_id,
        app::services::vault::NewDocument {
            title,
            kind: "contract",
            legal_case_id: Some(case_id),
            contact_id: None,
            uploaded_by_id: Some(admin_id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF_BYTES.to_vec(),
    )
    .await
}

async fn generation(
    firm_id: i64,
    admin_id: i64,
    case_id: i64,
    document_id: Option<i64>,
    request: &str,
) -> laravel::Result<()> {
    let values = laravel::crypt::encrypt_string("{\"cliente\":\"Maria Cliente\",\"cpf\":\"529.982.247-25\"}")?;
    db::query!(
        "INSERT INTO document_generations
            (firm_id, request_id, template_id, template_version_id, legal_case_id, vault_document_id, values_encrypted, created_by_id)
         VALUES ({firm_id}, {request}, 1, 1, {case_id}, {document_id}, {values}, {admin_id})"
    )
    .insert()
    .await?;
    Ok(())
}

async fn generation_scrubbed(request: &str) -> laravel::Result<bool> {
    Ok(db::query!("SELECT values_encrypted IS NULL AND scrubbed_at IS NOT NULL FROM document_generations WHERE request_id = {request}")
        .scalar::<bool>()
        .await?
        .unwrap_or(false))
}

#[laravel::test]
async fn the_case_purge_skips_documents_under_legal_hold_or_inside_their_retention(
    _: Application,
) -> laravel::Result<()> {
    let firm = firm().await?;
    let admin = admin().await?;
    let _disk = laravel::storage::fake(app::config::filesystems::VAULT_DISK)?;
    let expired = case(firm.id, "archived", Some(years_ago(6))).await?;
    let (plain, held, inside) = seed_held_and_retained_documents(firm.id, admin.id, expired.id).await?;

    let report = retention::purge(retention::today()?).await?;
    assert_eq!(
        report.vault_documents_erased, 1,
        "only the document with no hold and no retention left"
    );
    assert!(is_erased(plain.id).await?);
    assert!(
        !is_erased(held.id).await?,
        "legal hold (#65) blocks the automatic purge"
    );
    assert!(
        !is_erased(inside.id).await?,
        "retention_ends_on in the future blocks it too"
    );
    assert_eq!(count_erased_versions(&held).await?, 0);

    // Once the hold is released and the period is over, the next run erases both.
    let yesterday = retention::today()?.yesterday()?;
    db::query!("UPDATE vault_documents SET legal_hold = FALSE WHERE id = {held.id}")
        .update()
        .await?;
    db::query!("UPDATE vault_documents SET retention_ends_on = {yesterday} WHERE id = {inside.id}")
        .update()
        .await?;
    let report = retention::purge(retention::today()?).await?;
    assert_eq!(report.vault_documents_erased, 2);
    Ok(())
}

/// Three documents of an expired case: one plain, one under legal hold, one whose retention runs past today. Each
/// document also has a version row, and the held and plain ones get a second version.
async fn seed_held_and_retained_documents(
    firm_id: i64,
    admin_id: i64,
    expired_id: i64,
) -> laravel::Result<(VaultDocument, VaultDocument, VaultDocument)> {
    let plain = case_document(firm_id, admin_id, expired_id, "Sem trava").await?;
    let held = case_document(firm_id, admin_id, expired_id, "Em litígio").await?;
    let inside = case_document(firm_id, admin_id, expired_id, "Guarda vigente").await?;
    let tomorrow = retention::today()?.tomorrow()?;
    db::query!("UPDATE vault_documents SET legal_hold = TRUE WHERE id = {held.id}")
        .update()
        .await?;
    db::query!("UPDATE vault_documents SET retention_ends_on = {tomorrow} WHERE id = {inside.id}")
        .update()
        .await?;
    // Held documents keep their versions too.
    db::query!(
        "INSERT INTO vault_document_versions (firm_id, document_id, version_number, disk, storage_path, data_key_encrypted, mime_type, size_bytes, sha256)
         SELECT firm_id, id, 2, disk, storage_path || '.v2', data_key_encrypted, mime_type, size_bytes, sha256
         FROM vault_documents WHERE id IN ({held.id}, {plain.id})"
    )
    .insert()
    .await?;
    Ok((plain, held, inside))
}

async fn is_erased(id: i64) -> laravel::Result<bool> {
    Ok(VaultDocument::find_or_fail(id).await?.erased_at.is_some())
}

/// A held document's version rows are not erased by the automatic purge.
async fn count_erased_versions(held: &VaultDocument) -> laravel::Result<i64> {
    let count = db::query!(
        "SELECT count(*) FROM vault_document_versions WHERE document_id = {held.id} AND erased_at IS NOT NULL"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    Ok(count)
}

#[laravel::test]
async fn the_case_purge_scrubs_template_generation_values_of_erased_documents(_: Application) -> laravel::Result<()> {
    let firm = firm().await?;
    let admin = admin().await?;
    let _disk = laravel::storage::fake(app::config::filesystems::VAULT_DISK)?;
    let expired = case(firm.id, "archived", Some(years_ago(6))).await?;
    let open = case(firm.id, "active", None).await?;
    let doc = case_document(firm.id, admin.id, expired.id, "Minuta").await?;
    let kept_doc = case_document(firm.id, admin.id, open.id, "Minuta aberta").await?;
    generation(firm.id, admin.id, expired.id, Some(doc.id), "gen-with-doc-0001").await?;
    generation(firm.id, admin.id, expired.id, None, "gen-no-doc-000001").await?;
    generation(firm.id, admin.id, open.id, Some(kept_doc.id), "gen-open-case-0001").await?;

    retention::purge_case(retention::today()?, &expired).await?;

    assert!(
        generation_scrubbed("gen-with-doc-0001").await?,
        "client name and CPF values are gone"
    );
    assert!(
        generation_scrubbed("gen-no-doc-000001").await?,
        "a draft with no document dies with its case"
    );
    assert!(
        !generation_scrubbed("gen-open-case-0001").await?,
        "an open case keeps its values"
    );
    Ok(())
}

#[laravel::test]
async fn signer_names_and_emails_are_scrubbed_five_years_after_the_request_closes(
    _: Application,
) -> laravel::Result<()> {
    let firm = firm().await?;
    let admin = admin().await?;
    let _disk = laravel::storage::fake(app::config::filesystems::VAULT_DISK)?;
    let doc = case_document(firm.id, admin.id, case(firm.id, "active", None).await?.id, "Contrato").await?;
    db::query!("UPDATE vault_documents SET lifecycle_state = 'aprovado' WHERE id = {doc.id}")
        .update()
        .await?;
    let ids = create_signature_requests(firm.id, admin.id, doc.id).await?;
    let (old, recent, open_id) = (ids[0], ids[1], ids[2]);
    // A long-closed request, a recently closed one, and one still open.
    db::query!("UPDATE signature_requests SET status = 'cancelled' WHERE id IN ({old}, {recent})")
        .update()
        .await?;
    db::query!("UPDATE signature_requests SET closed_at = now() - interval '6 years' WHERE id = {old}")
        .update()
        .await?;
    assert_closed_stamps(recent, open_id).await?;

    let report = retention::purge(retention::today()?).await?;
    assert_eq!(report.signers_scrubbed, 1);
    let views = |id: i64| async move { app::services::signing::signer_views(firm.id, id).await };
    assert_eq!(views(old).await?[0].email, "[removido]");
    assert_eq!(views(recent).await?[0].email, "recente@example.com.br");
    assert_eq!(views(open_id).await?[0].email, "aberto@example.com.br");
    assert_eq!(
        retention::purge(retention::today()?).await?.signers_scrubbed,
        0,
        "idempotent"
    );
    Ok(())
}

/// One signature request per signer email on `doc_id`. Returns the request ids in the order of the emails.
async fn create_signature_requests(firm_id: i64, admin_id: i64, doc_id: i64) -> laravel::Result<Vec<i64>> {
    let mut ids = Vec::new();
    for email in [
        "velho@example.com.br",
        "recente@example.com.br",
        "aberto@example.com.br",
    ] {
        let id = app::services::signing::create(
            firm_id,
            admin_id,
            doc_id,
            &[app::services::signing::NewSigner {
                name: "Signatário",
                email,
                contact_id: None,
            }],
        )
        .await?;
        ids.push(id);
    }
    Ok(ids)
}

/// The trigger stamps `closed_at` on the terminal transition, and an open request has no stamp.
async fn assert_closed_stamps(recent: i64, open_id: i64) -> laravel::Result<()> {
    assert!(
        db::query!("SELECT closed_at IS NOT NULL FROM signature_requests WHERE id = {recent}")
            .scalar::<bool>()
            .await?
            .unwrap_or(false),
        "the trigger stamps closed_at on the terminal transition"
    );
    assert!(
        db::query!("SELECT closed_at IS NULL FROM signature_requests WHERE id = {open_id}")
            .scalar::<bool>()
            .await?
            .unwrap_or(false)
    );
    Ok(())
}

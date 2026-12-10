//! Retention periods and the view-log trigger (#105, #81 round 2 F5 and I11; ADR 0019).
//!
//! Periods (#81 F5): publication text linked to a case, and manually entered STF texts, 5 years after the case's final
//! archiving (`closed_on`); credential reveals, 5 years after each reveal; sealed-case views, 5 years after the view
//! or after the case's final archiving, whichever is later. Lei 13.709/2018 (LGPD) Art. 16: "Os dados pessoais serão
//! eliminados após o término de seu tratamento […], autorizada a conservação para as seguintes finalidades: I -
//! cumprimento de obrigação legal ou regulatória pelo controlador; […]".

use app::models::{
    ActivityLog, Firm, LegalCase, Publication, PublicationRevision, SealedCaseView, User, record_activity,
};
use app::seeders;
use app::services::retention::{self, PurgeReport};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::{ToSpan, civil};
use serde_json::json;

const PUBLICATION_TEXT: &str = "Intimação para manifestação em 15 dias";

async fn firm() -> laravel::Result<Firm> {
    Ok(Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm"))
}

async fn admin() -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded admin"))
}

fn years_ago(years: i64) -> civil::Date {
    retention::today()
        .expect("today")
        .checked_sub(years.years())
        .expect("date")
}

/// A case with this status and closing date.
async fn case(firm_id: i64, status: &str, closed_on: Option<civil::Date>) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm_id,
        status: status,
        closed_on: closed_on,
    })
    .await
}

/// A publication linked to `legal_case`, with one revision.
async fn linked_publication(legal_case: &LegalCase, source: &str) -> laravel::Result<Publication> {
    let publication = create!(Publication::factory() {
        firm_id: legal_case.firm_id,
        source: source,
        raw_text: format!("<p>{PUBLICATION_TEXT}</p>"),
        raw_payload: json!({ "texto": PUBLICATION_TEXT }),
        source_url: Some("https://comunicaapi.pje.jus.br/api/v1/comunicacao/1/certidao".to_string()),
        legal_case_id: Some(legal_case.id),
        status: "matched",
    })
    .await?;
    create!(PublicationRevision {
        firm_id: legal_case.firm_id,
        publication_id: publication.id,
        raw_payload: json!({ "texto": PUBLICATION_TEXT }),
        content_sha256: "1".repeat(64),
    })
    .await?;
    Ok(publication)
}

async fn revisions(publication_id: i64) -> laravel::Result<usize> {
    Ok(PublicationRevision::query()
        .filter(PublicationRevision::publication_id.eq(publication_id))
        .get()
        .await?
        .len())
}

fn is_scrubbed(publication: &Publication) -> bool {
    publication.content_purged_at.is_some()
        && publication.raw_text.is_empty()
        && publication.raw_payload == json!({})
        && publication.sealed_content.is_none()
        && publication.source_url.is_none()
}

/// Inserts a view `years` years (and one day) ago, bypassing the model to set the date.
async fn view(legal_case: &LegalCase, user_id: i64, years: i64) -> laravel::Result<i64> {
    let firm_id = legal_case.firm_id;
    let case_id = legal_case.id;
    let interval = format!("{years} years 1 day");
    let id: Option<i64> = db::query!(
        "INSERT INTO sealed_case_views (firm_id, legal_case_id, user_id, surface, viewed_at) \
         VALUES ({firm_id}, {case_id}, {user_id}, 'dossier', now() AT TIME ZONE 'UTC' - {interval}::interval) RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    Ok(id.expect("view id"))
}

async fn view_exists(id: i64) -> laravel::Result<bool> {
    SealedCaseView::query().filter(SealedCaseView::id.eq(id)).exists().await
}

/// A sealed case whose own view rows can be written: a factory case marked sealed.
async fn sealed_case(
    firm_id: i64,
    admin_id: i64,
    status: &str,
    closed_on: Option<civil::Date>,
) -> laravel::Result<LegalCase> {
    let mut legal_case = case(firm_id, status, closed_on).await?;
    legal_case.seal(admin_id).await?;
    Ok(legal_case)
}

#[laravel::test]
async fn publication_text_is_scrubbed_five_years_after_final_archiving(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = firm().await?;

    // Archived 5 years and one day ago: past its period. Closed exactly 5 years ago: still within it.
    let expired = case(
        firm.id,
        "archived",
        Some(years_ago(5).checked_sub(1.day()).expect("date")),
    )
    .await?;
    let last_day = case(firm.id, "closed", Some(years_ago(5))).await?;
    let recent = case(firm.id, "closed", Some(years_ago(4))).await?;
    // Never purged: a case without `closed_on`, and a reopened case that kept an old `closed_on`.
    let no_date = case(firm.id, "closed", None).await?;
    let reopened = case(firm.id, "active", Some(years_ago(10))).await?;

    let p_expired = linked_publication(&expired, "djen").await?;
    // Manually entered STF texts follow the same period (#81 H7).
    let p_stf = linked_publication(&expired, "stf_manual").await?;
    let kept = [
        linked_publication(&last_day, "djen").await?,
        linked_publication(&recent, "djen").await?,
        linked_publication(&no_date, "djen").await?,
        linked_publication(&reopened, "djen").await?,
    ];

    let report = retention::purge(retention::today()?).await?;
    assert_eq!(report.publications_scrubbed, 2);
    assert_eq!(report.revisions_deleted, 2);

    for publication in [&p_expired, &p_stf] {
        let row = Publication::find_or_fail(publication.id).await?;
        assert!(is_scrubbed(&row), "past its period");
        // The row stays, so deadlines and reviews keep their link.
        assert_eq!(row.legal_case_id, Some(expired.id));
        assert_eq!(revisions(row.id).await?, 0);
    }
    for publication in &kept {
        let row = Publication::find_or_fail(publication.id).await?;
        assert!(row.content_purged_at.is_none());
        assert!(row.raw_text.contains(PUBLICATION_TEXT));
        assert_eq!(revisions(row.id).await?, 1);
    }

    // Idempotent: a second run purges nothing.
    assert_eq!(retention::purge(retention::today()?).await?, PurgeReport::default());

    Ok(())
}

#[laravel::test]
async fn a_sealed_publication_loses_its_encrypted_content_too(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = firm().await?;
    let admin = admin().await?;
    let legal_case = case(firm.id, "closed", Some(years_ago(6))).await?;
    let publication = linked_publication(&legal_case, "djen").await?;
    let mut sealed = legal_case.clone();
    sealed.seal(admin.id).await?;
    assert!(
        Publication::find_or_fail(publication.id)
            .await?
            .sealed_content
            .is_some()
    );

    retention::purge(retention::today()?).await?;

    let row = Publication::find_or_fail(publication.id).await?;
    assert!(is_scrubbed(&row));
    assert!(row.content().raw_text.is_empty());
    // The publication page says why the text is gone.
    app.get(format!("/erp/juridico/publicacoes/{}", publication.id))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals(
            "publication.text",
            "Texto eliminado: prazo de retenção de 5 anos após o arquivamento definitivo do processo (LGPD).",
        );

    Ok(())
}

#[laravel::test]
async fn credential_reveals_are_deleted_five_years_after_each_reveal(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = firm().await?;
    let admin = admin().await?;

    let mut ids = Vec::new();
    for (action, years) in [
        ("court_credential.revealed", 6),
        ("court_credential.revealed", 4),
        ("court_credential.created", 6),
    ] {
        let log = record_activity(
            Some(firm.id),
            Some(admin.id),
            action,
            Some("CourtCredential"),
            Some(1),
            json!({}),
        )
        .await?;
        let id = log.id;
        let interval = format!("{years} years");
        db::query!("UPDATE activity_log SET created_at = created_at - {interval}::interval WHERE id = {id}")
            .update()
            .await?;
        ids.push(id);
    }

    let report = retention::purge(retention::today()?).await?;
    assert_eq!(report.reveal_logs_deleted, 1);
    let remaining: Vec<i64> = ActivityLog::query()
        .filter(ActivityLog::id.is_in(&ids))
        .get()
        .await?
        .into_iter()
        .map(|l| l.id)
        .collect();
    // Only the old reveal goes; a recent reveal and the rest of the activity log stay.
    assert_eq!(remaining, vec![ids[1], ids[2]]);

    Ok(())
}

#[laravel::test]
async fn views_expire_five_years_after_the_view_or_the_archiving_whichever_is_later(
    app: Application,
) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = firm().await?;
    let admin = admin().await?;

    let archived_long_ago = sealed_case(firm.id, admin.id, "archived", Some(years_ago(6))).await?;
    let archived_recently = sealed_case(firm.id, admin.id, "closed", Some(years_ago(2))).await?;
    let open = sealed_case(firm.id, admin.id, "active", None).await?;

    // Old view, case archived long ago: both clocks ran out.
    let gone = view(&archived_long_ago, admin.id, 6).await?;
    // Recent view, case archived long ago: the view's own clock still runs.
    let recent_view = view(&archived_long_ago, admin.id, 3).await?;
    // Old view, case archived recently: the archiving clock still runs.
    let recent_archiving = view(&archived_recently, admin.id, 7).await?;
    // Recent view, recent archiving.
    let both_recent = view(&archived_recently, admin.id, 1).await?;
    // Old view of a case still open: kept until 5 years after it is archived.
    let still_open = view(&open, admin.id, 9).await?;

    let report = retention::purge(retention::today()?).await?;
    assert_eq!(report.views_deleted, 1);
    assert!(!view_exists(gone).await?);
    for kept in [recent_view, recent_archiving, both_recent, still_open] {
        assert!(view_exists(kept).await?, "within its period");
    }
    assert_eq!(retention::purge(retention::today()?).await?, PurgeReport::default());

    Ok(())
}

#[laravel::test]
async fn the_view_log_stays_append_only_outside_the_erasure_writes(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = firm().await?;
    let admin = admin().await?;
    let legal_case = sealed_case(firm.id, admin.id, "archived", Some(years_ago(6))).await?;
    let old = view(&legal_case, admin.id, 6).await?;
    let recent = view(&legal_case, admin.id, 1).await?;

    // Ordinary writes are refused, even of an expired row.
    assert!(
        db::query!("DELETE FROM sealed_case_views WHERE id = {old}")
            .delete()
            .await
            .is_err()
    );
    assert!(
        db::query!("UPDATE sealed_case_views SET surface = 'deadline' WHERE id = {old}")
            .update()
            .await
            .is_err()
    );

    // With the erasure setting, a row still within its period can't be deleted…
    let refused = retention::with_erasure(async || {
        db::query!("DELETE FROM sealed_case_views WHERE id = {recent}")
            .delete()
            .await
    })
    .await;
    assert!(refused.is_err());
    // …and an update other than the pseudonymization is refused.
    let refused = retention::with_erasure(async || {
        db::query!("UPDATE sealed_case_views SET viewed_at = now() WHERE id = {recent}")
            .update()
            .await
    })
    .await;
    assert!(refused.is_err());
    let refused = retention::with_erasure(async || {
        db::query!("UPDATE sealed_case_views SET user_id = NULL, user_pseudonym = 'qualquer' WHERE id = {recent}")
            .update()
            .await
    })
    .await;
    assert!(refused.is_err(), "only a usuario_removido_ pseudonym");

    // The pseudonymization itself is accepted.
    let pseudonymized = retention::with_erasure(async || {
        db::query!(
            "UPDATE sealed_case_views SET user_id = NULL, user_pseudonym = 'usuario_removido_x' WHERE id = {recent}"
        )
        .update()
        .await
    })
    .await?;
    assert_eq!(pseudonymized, 1);
    // A pseudonym is never rewritten.
    let refused = retention::with_erasure(async || {
        db::query!("UPDATE sealed_case_views SET user_pseudonym = 'usuario_removido_y' WHERE id = {recent}")
            .update()
            .await
    })
    .await;
    assert!(refused.is_err());

    // The job's transaction-local setting doesn't leak: after a run, a plain delete is refused again.
    let report = retention::purge(retention::today()?).await?;
    assert_eq!(report.views_deleted, 1);
    assert!(
        db::query!("DELETE FROM sealed_case_views WHERE id = {recent}")
            .delete()
            .await
            .is_err()
    );

    Ok(())
}

#[laravel::test]
async fn the_view_log_no_longer_blocks_deleting_a_user_or_a_case(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = firm().await?;
    let admin = admin().await?;
    let viewer = create!(User::factory() { name: "Visitante" }).await?;
    let legal_case = sealed_case(firm.id, admin.id, "active", None).await?;
    let by_viewer = view(&legal_case, viewer.id, 0).await?;

    let viewer_id = viewer.id;
    db::query!("DELETE FROM users WHERE id = {viewer_id}").delete().await?;
    let case_id = legal_case.id;
    db::query!("DELETE FROM case_members WHERE legal_case_id = {case_id}")
        .delete()
        .await?;
    db::query!("DELETE FROM legal_cases WHERE id = {case_id}")
        .delete()
        .await?;

    // The row keeps its ids.
    let row = SealedCaseView::find_or_fail(by_viewer).await?;
    assert_eq!(row.user_id, Some(viewer_id));
    assert_eq!(row.legal_case_id, case_id);

    Ok(())
}

#[laravel::test]
async fn the_retention_job_runs_and_logs_counts_only(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = firm().await?;
    let legal_case = case(firm.id, "archived", Some(years_ago(7))).await?;
    let publication = linked_publication(&legal_case, "djen").await?;

    let logs_before = ActivityLog::query().get().await?.len();
    app::jobs::ApplyRetention.handle().await?;

    assert!(is_scrubbed(&Publication::find_or_fail(publication.id).await?));
    // Nothing about the run reaches the activity log (counts go to the tracing log only).
    assert_eq!(ActivityLog::query().get().await?.len(), logs_before);

    // A case that reaches its period later is purged by a later run, never twice.
    let mut later = case(firm.id, "active", None).await?;
    let later_publication = linked_publication(&later, "djen").await?;
    app::jobs::ApplyRetention.handle().await?;
    assert!(
        Publication::find_or_fail(later_publication.id)
            .await?
            .content_purged_at
            .is_none()
    );
    update!(later {
        status: "closed",
        closed_on: Some(years_ago(6)),
    })
    .await?;
    app::jobs::ApplyRetention.handle().await?;
    assert!(is_scrubbed(&Publication::find_or_fail(later_publication.id).await?));

    Ok(())
}

#[laravel::test]
async fn a_scrubbed_sealed_case_can_still_be_lifted_and_released(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = firm().await?;
    let admin = admin().await?;
    let legal_case = case(firm.id, "archived", Some(years_ago(6))).await?;
    let publication = linked_publication(&legal_case, "djen").await?;
    let mut sealed = legal_case.clone();
    sealed.seal(admin.id).await?;
    retention::purge(retention::today()?).await?;

    app.post(format!("/erp/juridico/cases/{}/levantamento-sigilo", legal_case.id))
        .acting_as(&admin)
        .form([
            ("lifted_on", "2026-11-30"),
            ("decision", "Decisão que levantou o sigilo"),
        ])
        .await
        .assert_redirect();
    app::services::sod::relax_rule(
        firm.id,
        admin.id,
        app::services::sod::SodRule::SecrecyLiftDecide,
        "Administrador único em teste de retenção.",
    )
    .await?;
    app.post(format!("/erp/juridico/cases/{}/liberacao", legal_case.id))
        .acting_as(&admin)
        .form([("confirm", "1")])
        .await
        .assert_redirect();

    assert!(!LegalCase::find_or_fail(legal_case.id).await?.is_sealed);
    let row = Publication::find_or_fail(publication.id).await?;
    assert!(is_scrubbed(&row), "the release doesn't bring the text back");
    assert_eq!(revisions(row.id).await?, 0);

    Ok(())
}

#[laravel::test]
async fn erasing_a_case_deletes_its_own_rag_chunks(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = firm().await?;
    let expired_case = case(firm.id, "archived", Some(years_ago(6))).await?;
    let active_case = case(firm.id, "active", None).await?;

    let firm_id = firm.id;
    let expired_id = expired_case.id;
    let active_id = active_case.id;
    let encrypted = laravel::crypt::encrypt_string("Resumo confidencial do processo")?;
    let vec_literal = format!("[{}]", vec!["0.01"; 1536].join(","));
    let expired_hash = "a".repeat(64);
    let active_hash = "b".repeat(64);
    for (cid, hash) in [(expired_id, expired_hash.as_str()), (active_id, active_hash.as_str())] {
        db::query!(
            "INSERT INTO rag_chunks (firm_id, source_type, source_id, chunk_index, content_encrypted, content_hash, embedding_model, embedding_dimensions, embedding)
             VALUES ({firm_id}, 'legal_case', {cid}, 0, {encrypted}, {hash}, 'gemini-embedding-001', 1536, {vec_literal}::vector)"
        )
        .insert()
        .await?;
    }

    retention::purge_case(retention::today()?, &expired_case).await?;

    let expired_chunks = db::query!(
        "SELECT COUNT(*) FROM rag_chunks WHERE firm_id = {firm_id} AND source_type = 'legal_case' AND source_id = {expired_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    let active_chunks = db::query!(
        "SELECT COUNT(*) FROM rag_chunks WHERE firm_id = {firm_id} AND source_type = 'legal_case' AND source_id = {active_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);

    assert_eq!(expired_chunks, 0);
    assert_eq!(active_chunks, 1);

    Ok(())
}

#[laravel::test]
async fn erasing_a_case_clears_external_source_identifiers_on_vault_documents(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = firm().await?;
    let admin = admin().await?;
    let _disk = laravel::storage::fake(app::config::filesystems::VAULT_DISK)?;
    let expired_case = case(firm.id, "archived", Some(years_ago(6))).await?;

    let (doc, created) = app::services::vault::import_external_bytes(
        firm.id,
        app::services::vault::NewDocument {
            title: "Contrato externo",
            kind: "contract",
            legal_case_id: Some(expired_case.id),
            contact_id: None,
            uploaded_by_id: Some(admin.id),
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
    .await?;
    assert!(created);

    let report = retention::purge_case(retention::today()?, &expired_case).await?;
    assert_eq!(report.vault_documents_erased, 1);

    let after = app::models::VaultDocument::find_or_fail(doc.id).await?;
    assert!(after.erased_at.is_some());
    assert!(after.external_connector.is_none());
    assert!(after.external_drive_id.is_none());
    assert!(after.external_item_id.is_none());
    assert!(after.external_etag.is_none());

    Ok(())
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
    app: Application,
) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = firm().await?;
    let admin = admin().await?;
    let _disk = laravel::storage::fake(app::config::filesystems::VAULT_DISK)?;
    let expired = case(firm.id, "archived", Some(years_ago(6))).await?;
    let plain = case_document(firm.id, admin.id, expired.id, "Sem trava").await?;
    let held = case_document(firm.id, admin.id, expired.id, "Em litígio").await?;
    let inside = case_document(firm.id, admin.id, expired.id, "Guarda vigente").await?;
    let tomorrow = retention::today()?.tomorrow()?;
    db::query!("UPDATE vault_documents SET legal_hold = TRUE WHERE id = {held.id}")
        .update()
        .await?;
    db::query!("UPDATE vault_documents SET retention_ends_on = {tomorrow} WHERE id = {inside.id}")
        .update()
        .await?;
    // Each document also has a version row: held documents keep it too.
    db::query!(
        "INSERT INTO vault_document_versions (firm_id, document_id, version_number, disk, storage_path, data_key_encrypted, mime_type, size_bytes, sha256)
         SELECT firm_id, id, 2, disk, storage_path || '.v2', data_key_encrypted, mime_type, size_bytes, sha256
         FROM vault_documents WHERE id IN ({held.id}, {plain.id})"
    )
    .insert()
    .await?;

    let report = retention::purge(retention::today()?).await?;
    assert_eq!(
        report.vault_documents_erased, 1,
        "only the document with no hold and no retention left"
    );
    let erased = |id: i64| async move {
        Ok::<bool, laravel::Error>(app::models::VaultDocument::find_or_fail(id).await?.erased_at.is_some())
    };
    assert!(erased(plain.id).await?);
    assert!(!erased(held.id).await?, "legal hold (#65) blocks the automatic purge");
    assert!(
        !erased(inside.id).await?,
        "retention_ends_on in the future blocks it too"
    );
    let held_versions_erased = db::query!(
        "SELECT count(*) FROM vault_document_versions WHERE document_id = {held.id} AND erased_at IS NOT NULL"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    assert_eq!(held_versions_erased, 0);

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

#[laravel::test]
async fn the_case_purge_scrubs_template_generation_values_of_erased_documents(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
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
    app: Application,
) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = firm().await?;
    let admin = admin().await?;
    let _disk = laravel::storage::fake(app::config::filesystems::VAULT_DISK)?;
    let doc = case_document(firm.id, admin.id, case(firm.id, "active", None).await?.id, "Contrato").await?;
    db::query!("UPDATE vault_documents SET lifecycle_state = 'aprovado' WHERE id = {doc.id}")
        .update()
        .await?;
    let mut ids = Vec::new();
    for email in [
        "velho@example.com.br",
        "recente@example.com.br",
        "aberto@example.com.br",
    ] {
        let id = app::services::signing::create(
            firm.id,
            admin.id,
            doc.id,
            &[app::services::signing::NewSigner {
                name: "Signatário",
                email,
                contact_id: None,
            }],
        )
        .await?;
        ids.push(id);
    }
    let (old, recent, open_id) = (ids[0], ids[1], ids[2]);
    // A long-closed request, a recently closed one, and one still open.
    db::query!("UPDATE signature_requests SET status = 'cancelled' WHERE id IN ({old}, {recent})")
        .update()
        .await?;
    db::query!("UPDATE signature_requests SET closed_at = now() - interval '6 years' WHERE id = {old}")
        .update()
        .await?;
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

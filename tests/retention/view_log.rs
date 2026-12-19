use super::{admin, case, firm, is_scrubbed, linked_publication, revisions, sealed_case, view, years_ago};
use app::models::{ActivityLog, LegalCase, Publication, SealedCaseView, User};
use app::services::retention::{self};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_view_log_stays_append_only_outside_the_erasure_writes(_: Application) -> laravel::Result<()> {
    let firm = firm().await?;
    let admin = admin().await?;
    let legal_case = sealed_case(firm.id, admin.id, "archived", Some(years_ago(6))).await?;
    let old = view(&legal_case, admin.id, 6).await?;
    let recent = view(&legal_case, admin.id, 1).await?;

    assert_ordinary_writes_refused(old).await;
    assert_erasure_setting_refuses(recent).await;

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
    assert_pseudonym_is_never_rewritten(recent).await;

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

/// Ordinary writes are refused, even of an expired row.
async fn assert_ordinary_writes_refused(old: i64) {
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
}

/// With the erasure setting, a row still within its period can't be deleted, can't have its time rewritten, and
/// can't be pseudonymized with a name that is not the removed-user marker.
async fn assert_erasure_setting_refuses(recent: i64) {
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
}

/// A pseudonym is never rewritten once it is set.
async fn assert_pseudonym_is_never_rewritten(recent: i64) {
    let refused = retention::with_erasure(async || {
        db::query!("UPDATE sealed_case_views SET user_pseudonym = 'usuario_removido_y' WHERE id = {recent}")
            .update()
            .await
    })
    .await;
    assert!(refused.is_err());
}

#[laravel::test]
async fn the_view_log_no_longer_blocks_deleting_a_user_or_a_case(_: Application) -> laravel::Result<()> {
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
async fn the_retention_job_runs_and_logs_counts_only(_: Application) -> laravel::Result<()> {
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

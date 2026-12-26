use super::{
    PUBLICATION_TEXT, admin, case, firm, is_scrubbed, linked_publication, revisions, sealed_case, view, view_exists,
    years_ago,
};
use app::models::{ActivityLog, Publication, record_activity};
use app::services::retention::{self, PurgeReport};
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::json;

#[laravel::test]
async fn publication_text_is_scrubbed_five_years_after_final_archiving(_: Application) -> laravel::Result<()> {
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
        assert_past_period_scrubbed(publication, expired.id).await?;
    }
    assert_kept_intact(&kept).await?;

    // Idempotent: a second run purges nothing.
    assert_eq!(retention::purge(retention::today()?).await?, PurgeReport::default());

    Ok(())
}

/// Past its period: the text is gone, the row stays linked to its case, and its revisions are deleted.
async fn assert_past_period_scrubbed(publication: &Publication, case_id: i64) -> laravel::Result<()> {
    let row = Publication::find_or_fail(publication.id).await?;
    assert!(is_scrubbed(&row), "past its period");
    // The row stays, so deadlines and reviews keep their link.
    assert_eq!(row.legal_case_id, Some(case_id));
    assert_eq!(revisions(row.id).await?, 0);
    Ok(())
}

/// Within its period: the text and its one revision are untouched.
async fn assert_kept_intact(kept: &[Publication]) -> laravel::Result<()> {
    for publication in kept {
        let row = Publication::find_or_fail(publication.id).await?;
        assert!(row.content_purged_at.is_none());
        assert!(row.raw_text.contains(PUBLICATION_TEXT));
        assert_eq!(revisions(row.id).await?, 1);
    }
    Ok(())
}

#[laravel::test]
async fn a_sealed_publication_loses_its_encrypted_content_too(app: Application) -> laravel::Result<()> {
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
    assert!(row.content().expect("readable").raw_text.is_empty());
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

/// Three credential activity rows backdated 6, 4 and 6 years: two reveals and a creation. Returns their ids.
async fn seed_reveal_logs(firm_id: i64, admin_id: i64) -> laravel::Result<Vec<i64>> {
    let mut ids = Vec::new();
    for (action, years) in [
        ("court_credential.revealed", 6),
        ("court_credential.revealed", 4),
        ("court_credential.created", 6),
    ] {
        let log = record_activity(
            Some(firm_id),
            Some(admin_id),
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
    Ok(ids)
}

#[laravel::test]
async fn credential_reveals_are_deleted_five_years_after_each_reveal(_: Application) -> laravel::Result<()> {
    let firm = firm().await?;
    let admin = admin().await?;

    let ids = seed_reveal_logs(firm.id, admin.id).await?;

    let report = retention::purge(retention::today()?).await?;
    assert_eq!(report.reveal_logs_deleted, 1);
    let remaining: Vec<i64> = ActivityLog::query()
        .filter(ActivityLog::id.is_in(&ids))
        .order_by(ActivityLog::id.asc())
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
    _: Application,
) -> laravel::Result<()> {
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

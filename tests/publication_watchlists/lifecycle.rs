use app::models::publication_watchlist::{KIND_CONTACT, KIND_CUSTOM_TERM, STATUS_LINKED};
use app::models::{Contact, FirmUser, LegalCase, PublicationWatchlist, PublicationWatchlistHit};
use app::services::publications::FakePublicationSource;
use app::services::publications::watchlist::{
    import_watchlist_for_firm, lifecycle::export_for_contact, purge_expired_hits, review,
};
use app::services::{contact_merge, crm_retention, member_removal};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::date;

use super::{World, djen_item, setup_world};
use crate::common::members::member_with_permissions;

async fn seed_contact_wl(firm_id: i64, contact: &Contact, user_id: i64) -> laravel::Result<PublicationWatchlist> {
    create!(PublicationWatchlist {
        firm_id,
        kind: KIND_CONTACT,
        contact_id: Some(contact.id),
        term: contact.name.clone(),
        purpose_note: None,
        active: true,
        created_by_user_id: Some(user_id),
    })
    .await
}

async fn ordered_hits(watchlist_id: i64) -> laravel::Result<Vec<PublicationWatchlistHit>> {
    PublicationWatchlistHit::query()
        .filter(PublicationWatchlistHit::watchlist_id.eq(watchlist_id))
        .order_by(PublicationWatchlistHit::source_id.asc())
        .get()
        .await
}

#[laravel::test]
async fn purge_expired_hits_removes_unlinked_and_keeps_linked(_: Application) -> laravel::Result<()> {
    let w = setup_world().await?;
    let wl = create!(PublicationWatchlist {
        firm_id: w.firm_a.id,
        kind: KIND_CUSTOM_TERM,
        contact_id: None,
        term: "Falência Acme Ltda",
        purpose_note: Some("Monitoramento preventivo".to_string()),
        active: true,
        created_by_user_id: Some(w.admin_a.id),
    })
    .await?;

    let source = FakePublicationSource::new(vec![
        djen_item(701, "PARTE 1", "<p>Falência Acme Ltda 1</p>", "10001233520248260100"),
        djen_item(702, "PARTE 2", "<p>Falência Acme Ltda 2</p>", "10001233520248260100"),
        djen_item(703, "PARTE 3", "<p>Falência Acme Ltda 3</p>", "10001233520248260100"),
    ]);
    import_watchlist_for_firm(w.firm_a.id, &source, date(2026, 11, 28), date(2026, 12, 2)).await?;

    let hits = ordered_hits(wl.id).await?;
    review::dismiss_hit(w.firm_a.id, hits[1].id, &w.admin_a, hits[1].revision).await?;
    review::link_hit(
        w.firm_a.id,
        hits[2].id,
        &w.admin_a,
        Some(w.contact_a.id),
        None,
        true,
        hits[2].revision,
    )
    .await?;

    let future = Timestamp::from_second(laravel::now().timestamp().as_second() + 31 * 86_400).unwrap();
    assert_eq!(purge_expired_hits(future).await?, 2);
    assert!(PublicationWatchlistHit::find(hits[0].id).await?.is_none());
    assert!(PublicationWatchlistHit::find(hits[1].id).await?.is_none());
    assert!(PublicationWatchlistHit::find(hits[2].id).await?.is_some());
    Ok(())
}

async fn link_to_case(w: &World, hit: &PublicationWatchlistHit, case_id: Option<i64>) -> laravel::Result<()> {
    review::link_hit(
        w.firm_a.id,
        hit.id,
        &w.admin_a,
        Some(w.contact_a.id),
        case_id,
        true,
        hit.revision,
    )
    .await?;
    Ok(())
}

fn export_fixture_source() -> FakePublicationSource {
    FakePublicationSource::new(vec![
        djen_item(
            801,
            "MARIA CLARA DE OLIVEIRA",
            "<p>Pendente</p>",
            "10001233520248260100",
        ),
        djen_item(802, "MARIA CLARA DE OLIVEIRA", "<p>Aberto</p>", "10001233520248260100"),
        djen_item(
            803,
            "MARIA CLARA DE OLIVEIRA",
            "<p>Sigiloso</p>",
            "10001233520248260100",
        ),
    ])
}

#[laravel::test]
async fn lgpd_export_excludes_pending_and_sealed_hits(_: Application) -> laravel::Result<()> {
    let w = setup_world().await?;
    let wl = seed_contact_wl(w.firm_a.id, &w.contact_a, w.admin_a.id).await?;
    let open_case = create!(LegalCase::factory() {
        firm_id: w.firm_a.id,
        contact_id: Some(w.contact_a.id),
        title: "Processo Aberto",
    })
    .await?;
    let sealed_case = create!(LegalCase::factory() {
        firm_id: w.firm_a.id,
        contact_id: Some(w.contact_a.id),
        title: "Processo Sigiloso",
        is_sealed: true,
    })
    .await?;

    let source = export_fixture_source();
    import_watchlist_for_firm(w.firm_a.id, &source, date(2026, 11, 28), date(2026, 12, 2)).await?;

    let hits = ordered_hits(wl.id).await?;
    link_to_case(&w, &hits[1], Some(open_case.id)).await?;
    link_to_case(&w, &hits[2], Some(sealed_case.id)).await?;

    let exported = export_for_contact(w.firm_a.id, w.contact_a.id).await?;
    assert_eq!(exported.len(), 1);
    assert_eq!(exported[0].id, hits[1].id);
    Ok(())
}

async fn assert_erased_cleanly(w: &World, wl_id: i64, hit_id: i64) -> laravel::Result<()> {
    let remaining_wl: i64 =
        db::query!("SELECT count(*) FROM publication_watchlists WHERE firm_id = {w.firm_a.id} AND id = {wl_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
    let remaining_hits: i64 =
        db::query!("SELECT count(*) FROM publication_watchlist_hits WHERE firm_id = {w.firm_a.id} AND id = {hit_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
    assert_eq!(remaining_wl, 0);
    assert_eq!(remaining_hits, 0);
    Ok(())
}

#[laravel::test]
async fn contact_merge_erasure_and_member_removal_clean_up_watchlists(_: Application) -> laravel::Result<()> {
    let w = setup_world().await?;
    let staff = member_with_permissions(&w.firm_a, &["law.publications.view", "law.publications.manage"]).await?;
    let lead_src =
        create!(Contact::factory() { firm_id: w.firm_a.id, name: "João Pedro Ferreira", contact_type: "lead" }).await?;
    let lead_dst =
        create!(Contact::factory() { firm_id: w.firm_a.id, name: "João Pedro Ferreira Filho", contact_type: "lead" })
            .await?;
    let wl_src = seed_contact_wl(w.firm_a.id, &lead_src, staff.id).await?;
    let wl_dst = seed_contact_wl(w.firm_a.id, &lead_dst, staff.id).await?;

    let source = FakePublicationSource::new(vec![djen_item(
        901,
        "JOÃO PEDRO FERREIRA",
        "<p>Intimação</p>",
        "10001233520248260100",
    )]);
    import_watchlist_for_firm(w.firm_a.id, &source, date(2026, 11, 28), date(2026, 12, 2)).await?;
    let hit = ordered_hits(wl_src.id).await?.into_iter().next().unwrap();
    review::dismiss_hit(w.firm_a.id, hit.id, &staff, hit.revision).await?;

    contact_merge::merge(&w.admin_a, w.firm_a.id, lead_src.id, lead_dst.id).await?;
    assert!(PublicationWatchlist::find(wl_src.id).await?.is_none());
    let moved_hit = PublicationWatchlistHit::find_or_fail(hit.id).await?;
    assert_eq!(
        (moved_hit.watchlist_id, moved_hit.contact_id),
        (wl_dst.id, Some(lead_dst.id))
    );

    remove_member_and_verify(&w, staff.id, wl_dst.id, hit.id).await?;
    assert!(crm_retention::request_erasure(w.firm_a.id, lead_dst.id, w.admin_a.id).await?);
    assert_erased_cleanly(&w, wl_dst.id, hit.id).await
}

async fn remove_member_and_verify(w: &World, staff_id: i64, wl_id: i64, hit_id: i64) -> laravel::Result<()> {
    let membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(w.firm_a.id) & FirmUser::user_id.eq(staff_id))
        .first_or_fail()
        .await?;
    member_removal::remove(membership.user_id, &membership, &Default::default()).await?;
    assert!(
        PublicationWatchlist::find_or_fail(wl_id)
            .await?
            .created_by_user_id
            .is_none()
    );
    assert!(
        PublicationWatchlistHit::find_or_fail(hit_id)
            .await?
            .reviewed_by_user_id
            .is_none()
    );
    Ok(())
}

#[laravel::test]
async fn contact_merge_preserves_linked_source_hit_over_unlinked_target_hit(_: Application) -> laravel::Result<()> {
    let w = setup_world().await?;
    let (lead_src, lead_dst, wl_src, wl_dst) = seed_duplicate_lead_watchlists(&w).await?;

    let source = FakePublicationSource::new(vec![djen_item(
        911,
        "ANA BEATRIZ NOGUEIRA",
        "<p>Intimação duplicada</p>",
        "10001233520248260100",
    )]);
    import_watchlist_for_firm(w.firm_a.id, &source, date(2026, 11, 28), date(2026, 12, 2)).await?;

    let src_hit = ordered_hits(wl_src.id).await?.into_iter().next().unwrap();
    let dst_hit = ordered_hits(wl_dst.id).await?.into_iter().next().unwrap();
    review::link_hit(
        w.firm_a.id,
        src_hit.id,
        &w.admin_a,
        Some(lead_src.id),
        None,
        true,
        src_hit.revision,
    )
    .await?;

    contact_merge::merge(&w.admin_a, w.firm_a.id, lead_src.id, lead_dst.id).await?;

    assert!(PublicationWatchlistHit::find(dst_hit.id).await?.is_none());
    let survivor = PublicationWatchlistHit::find_or_fail(src_hit.id).await?;
    assert_eq!(survivor.status, STATUS_LINKED);
    assert_eq!(survivor.watchlist_id, wl_dst.id);
    assert_eq!(survivor.contact_id, Some(lead_dst.id));
    Ok(())
}

async fn seed_duplicate_lead_watchlists(
    w: &World,
) -> laravel::Result<(Contact, Contact, PublicationWatchlist, PublicationWatchlist)> {
    let lead_src = create!(Contact::factory() {
        firm_id: w.firm_a.id,
        name: "Ana Beatriz Nogueira",
        contact_type: "lead",
    })
    .await?;
    let lead_dst = create!(Contact::factory() {
        firm_id: w.firm_a.id,
        name: "Ana Beatriz Nogueira",
        contact_type: "lead",
    })
    .await?;
    let wl_src = seed_contact_wl(w.firm_a.id, &lead_src, w.admin_a.id).await?;
    let wl_dst = seed_contact_wl(w.firm_a.id, &lead_dst, w.admin_a.id).await?;
    Ok((lead_src, lead_dst, wl_src, wl_dst))
}

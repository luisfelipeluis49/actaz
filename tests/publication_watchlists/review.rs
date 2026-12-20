use app::models::publication_watchlist::{KIND_CONTACT, STATUS_DISMISSED, STATUS_LINKED};
use app::models::{LegalCase, PublicationWatchlist, PublicationWatchlistHit};
use app::services::publications::FakePublicationSource;
use app::services::publications::watchlist::import_watchlist_for_firm;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use serde_json::json;

use super::{World, djen_item, setup_world};
use crate::common::members::member_with_permissions;

async fn seed_pending_hit(w: &World, source_id: i64) -> laravel::Result<PublicationWatchlistHit> {
    let wl = create!(PublicationWatchlist {
        firm_id: w.firm_a.id,
        kind: KIND_CONTACT,
        contact_id: Some(w.contact_a.id),
        term: w.contact_a.name.clone(),
        purpose_note: None,
        active: true,
        created_by_user_id: Some(w.admin_a.id),
    })
    .await?;
    let source = FakePublicationSource::new(vec![djen_item(
        source_id,
        "MARIA CLARA DE OLIVEIRA",
        "<p>Despacho publicado no DJEN.</p>",
        "10001233520248260100",
    )]);
    import_watchlist_for_firm(w.firm_a.id, &source, date(2026, 11, 28), date(2026, 12, 2)).await?;
    PublicationWatchlistHit::query()
        .filter(PublicationWatchlistHit::firm_id.eq(w.firm_a.id) & PublicationWatchlistHit::watchlist_id.eq(wl.id))
        .first_or_fail()
        .await
}

#[laravel::test]
async fn link_hit_rejects_unconfirmed_homonym_hidden_cases_and_stale_revision(app: Application) -> laravel::Result<()> {
    let w = setup_world().await?;
    let hit = seed_pending_hit(&w, 601).await?;
    let visible_case = create!(LegalCase::factory() { firm_id: w.firm_a.id, title: "Processo Visível" }).await?;
    let foreign_case = create!(LegalCase::factory() { firm_id: w.firm_b.id, title: "Processo B" }).await?;
    let sealed_case =
        create!(LegalCase::factory() { firm_id: w.firm_a.id, title: "Sigiloso", is_sealed: true }).await?;
    let lawyer = member_with_permissions(&w.firm_a, &["law.publications.view", "law.publications.manage"]).await?;
    let url = format!(
        "/erp/juridico/publicacoes/monitoramento-nomes/resultados/{}/vincular",
        hit.id
    );

    let unconfirmed = json!({ "homonym_confirmed": false, "legal_case_id": visible_case.id, "revision": hit.revision });
    app.post(&url)
        .acting_as(&lawyer)
        .json(&unconfirmed)
        .await
        .assert_unprocessable();

    let foreign = json!({ "homonym_confirmed": true, "legal_case_id": foreign_case.id, "revision": hit.revision });
    app.post(&url)
        .acting_as(&lawyer)
        .json(&foreign)
        .await
        .assert_not_found();

    let sealed = json!({ "homonym_confirmed": true, "legal_case_id": sealed_case.id, "revision": hit.revision });
    app.post(&url).acting_as(&lawyer).json(&sealed).await.assert_not_found();

    let stale = json!({ "homonym_confirmed": true, "legal_case_id": visible_case.id, "revision": hit.revision + 5 });
    app.post(&url).acting_as(&lawyer).json(&stale).await.assert_status(409);
    Ok(())
}

#[laravel::test]
async fn link_hit_succeeds_with_homonym_confirmation_and_rejects_replay(app: Application) -> laravel::Result<()> {
    let w = setup_world().await?;
    let hit = seed_pending_hit(&w, 603).await?;
    let visible_case = create!(LegalCase::factory() { firm_id: w.firm_a.id, title: "Processo Visível" }).await?;
    let url = format!(
        "/erp/juridico/publicacoes/monitoramento-nomes/resultados/{}/vincular",
        hit.id
    );

    let payload = json!({
        "homonym_confirmed": true,
        "contact_id": w.contact_a.id,
        "legal_case_id": visible_case.id,
        "revision": hit.revision
    });
    app.post(&url)
        .acting_as(&w.admin_a)
        .json(&payload)
        .await
        .assert_redirect();

    let linked = PublicationWatchlistHit::find_or_fail(hit.id).await?;
    assert_eq!(linked.status, STATUS_LINKED);
    assert!(linked.homonym_confirmed);
    assert_eq!(linked.legal_case_id, Some(visible_case.id));
    assert_eq!(linked.revision, hit.revision + 1);

    let replay = json!({ "homonym_confirmed": true, "legal_case_id": visible_case.id, "revision": linked.revision });
    app.post(&url)
        .acting_as(&w.admin_a)
        .json(&replay)
        .await
        .assert_unprocessable();
    Ok(())
}

#[laravel::test]
async fn dismiss_hit_marks_dismissed_and_rejects_replay(app: Application) -> laravel::Result<()> {
    let w = setup_world().await?;
    let hit = seed_pending_hit(&w, 602).await?;
    let url = format!(
        "/erp/juridico/publicacoes/monitoramento-nomes/resultados/{}/descartar",
        hit.id
    );

    app.post(&url)
        .acting_as(&w.admin_a)
        .json(json!({ "revision": hit.revision }))
        .await
        .assert_redirect();

    let dismissed = PublicationWatchlistHit::find_or_fail(hit.id).await?;
    assert_eq!(dismissed.status, STATUS_DISMISSED);
    assert_eq!(dismissed.reviewed_by_user_id, Some(w.admin_a.id));
    assert!(dismissed.reviewed_at.is_some());

    app.post(&url)
        .acting_as(&w.admin_a)
        .json(json!({ "revision": dismissed.revision }))
        .await
        .assert_unprocessable();
    Ok(())
}

#[laravel::test]
async fn destroy_rejects_watchlist_with_linked_hits(app: Application) -> laravel::Result<()> {
    let w = setup_world().await?;
    let hit = seed_pending_hit(&w, 604).await?;
    let link_url = format!(
        "/erp/juridico/publicacoes/monitoramento-nomes/resultados/{}/vincular",
        hit.id
    );
    app.post(&link_url)
        .acting_as(&w.admin_a)
        .json(json!({ "homonym_confirmed": true, "contact_id": w.contact_a.id, "revision": hit.revision }))
        .await
        .assert_redirect();

    let delete_url = format!("/erp/juridico/publicacoes/monitoramento-nomes/{}", hit.watchlist_id);
    app.delete(&delete_url)
        .acting_as(&w.admin_a)
        .await
        .assert_unprocessable();

    assert!(PublicationWatchlist::find(hit.watchlist_id).await?.is_some());
    assert!(PublicationWatchlistHit::find(hit.id).await?.is_some());
    Ok(())
}

#[laravel::test]
async fn hides_sealed_case_hits_and_pickers_from_outsider_viewer(app: Application) -> laravel::Result<()> {
    let w = setup_world().await?;
    let (hits, sealed_id) = seed_sealed_and_pending_hits(&w).await?;

    app.post(format!(
        "/erp/juridico/publicacoes/monitoramento-nomes/resultados/{}/vincular",
        hits[0].id
    ))
    .acting_as(&w.admin_a)
    .json(json!({ "homonym_confirmed": true, "legal_case_id": sealed_id, "revision": hits[0].revision }))
    .await
    .assert_redirect();

    assert_outsider_cannot_see_sealed_hit(&app, &w, hits[1].id).await
}

async fn seed_sealed_and_pending_hits(w: &World) -> laravel::Result<(Vec<PublicationWatchlistHit>, i64)> {
    let wl = create!(PublicationWatchlist {
        firm_id: w.firm_a.id,
        kind: KIND_CONTACT,
        contact_id: Some(w.contact_a.id),
        term: w.contact_a.name.clone(),
        purpose_note: None,
        active: true,
        created_by_user_id: Some(w.admin_a.id),
    })
    .await?;
    let sealed = create!(LegalCase::factory() {
        firm_id: w.firm_a.id,
        title: "Sigiloso Estrito",
        is_sealed: true,
        strict_seal: true,
    })
    .await?;
    let source = FakePublicationSource::new(vec![
        djen_item(
            611,
            "MARIA CLARA DE OLIVEIRA",
            "<p>Sigiloso</p>",
            "10001233520248260100",
        ),
        djen_item(
            612,
            "MARIA CLARA DE OLIVEIRA",
            "<p>Pendente</p>",
            "10001233520248260100",
        ),
    ]);
    import_watchlist_for_firm(w.firm_a.id, &source, date(2026, 11, 28), date(2026, 12, 2)).await?;
    let hits = PublicationWatchlistHit::query()
        .filter(PublicationWatchlistHit::watchlist_id.eq(wl.id))
        .order_by(PublicationWatchlistHit::source_id.asc())
        .get()
        .await?;
    Ok((hits, sealed.id))
}

async fn assert_outsider_cannot_see_sealed_hit(
    app: &Application,
    w: &World,
    visible_hit_id: i64,
) -> laravel::Result<()> {
    let outsider = member_with_permissions(&w.firm_a, &["law.publications.view"]).await?;
    let base = "/erp/juridico/publicacoes/monitoramento-nomes";

    app.get(format!("{base}?status=linked"))
        .acting_as(&outsider)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("hits", json!([]))
        .equals("contacts", json!([]))
        .equals("cases", json!([]))
        .equals(
            "counts",
            json!([
                { "key": "pending_review", "count": 1 },
                { "key": "linked", "count": 0 },
                { "key": "dismissed", "count": 0 },
                { "key": "all", "count": 1 }
            ]),
        );

    app.get(format!("{base}?status=all"))
        .acting_as(&outsider)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("hits", 1)
        .equals("hits.0.id", visible_hit_id);
    Ok(())
}

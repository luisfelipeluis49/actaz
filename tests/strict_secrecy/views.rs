use super::{Fixture, assert_no_secret, deadline_with_proof, fixture, linked_publication, views_of};
use app::config::filesystems::VAULT_DISK;
use app::models::legal_case::SEALED_TITLE;
use app::models::{LegalCase, SealedCaseView};
use laravel::db;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;

#[laravel::test]
async fn opening_a_sealed_dossier_logs_one_view_with_ids_only(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;

    app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.partner_out)
        .await
        .assert_ok();

    let views = views_of(f.sealed.id).await?;
    assert_eq!(views.len(), 1, "one insert per page view");
    assert_eq!(views[0].firm_id, f.firm_a.id);
    assert_eq!(views[0].user_id, Some(f.partner_out.id));
    assert_eq!(views[0].surface, "dossier");
    assert_view_row_holds_ids_only(&views[0]).await?;

    // The panel shows the log to whoever sees the case.
    app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.responsible)
        .await
        .assert_inertia()
        .has_count("confidentiality.views", 2)
        .equals("confidentiality.views.0.surface", "dossier")
        .equals("confidentiality.views.1.user_name", f.partner_out.name.clone());

    assert_append_only(&f, &views[0]).await?;
    assert_refused_views_not_logged(&app, &f).await?;

    Ok(())
}

/// The raw row holds ids, the surface and a timestamp: no case text.
async fn assert_view_row_holds_ids_only(view: &SealedCaseView) -> laravel::Result<()> {
    let id = view.id;
    let raw: Option<String> = db::query!("SELECT row_to_json(v)::text FROM sealed_case_views v WHERE id = {id}")
        .scalar()
        .await?;
    let raw = raw.expect("view row");
    assert_no_secret(&raw);
    assert!(!raw.contains(SEALED_TITLE));
    Ok(())
}

/// Append-only: the database refuses updates and deletes of a view row.
async fn assert_append_only(f: &Fixture, view: &SealedCaseView) -> laravel::Result<()> {
    let id = view.id;
    let updated = db::query!("UPDATE sealed_case_views SET surface = 'x' WHERE id = {id}")
        .statement()
        .await;
    assert!(updated.is_err());
    let deleted = db::query!("DELETE FROM sealed_case_views WHERE id = {id}")
        .statement()
        .await;
    assert!(deleted.is_err());
    assert_eq!(views_of(f.sealed.id).await?.len(), 2);
    Ok(())
}

/// Refused views are not logged, and an unsealed case's dossier logs nothing.
async fn assert_refused_views_not_logged(app: &Application, f: &Fixture) -> laravel::Result<()> {
    app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.associate)
        .await
        .assert_not_found();
    let plain = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Processo comum",
    })
    .await?;
    app.get(format!("/erp/juridico/cases/{}", plain.id))
        .acting_as(&f.partner_in)
        .await
        .assert_ok();
    assert!(views_of(plain.id).await?.is_empty());
    assert_eq!(views_of(f.sealed.id).await?.len(), 2);
    let total = SealedCaseView::query().count().await?;
    assert_eq!(total, 2);
    Ok(())
}

#[laravel::test]
async fn the_deadline_proof_and_publication_pages_log_their_surface(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    storage::fake(VAULT_DISK)?;
    let (deadline, proof) = deadline_with_proof(&app, &f, &f.partner_in).await?;
    let publication = linked_publication(&app, &f).await?;
    let before = views_of(f.sealed.id).await?.len();

    for path in [
        format!("/erp/juridico/prazos/{}", deadline.id),
        format!("/erp/juridico/prazos/{}/comprovantes/{}", deadline.id, proof.id),
        format!("/erp/juridico/publicacoes/{}", publication.id),
        format!("/erp/juridico/cases/{}/editar", f.sealed.id),
    ] {
        app.get(path).acting_as(&f.responsible).await.assert_ok();
    }

    let surfaces: Vec<String> = views_of(f.sealed.id)
        .await?
        .into_iter()
        .skip(before)
        .map(|v| v.surface)
        .collect();
    assert_eq!(surfaces, ["deadline", "filing_proof", "publication", "case_edit"]);

    Ok(())
}

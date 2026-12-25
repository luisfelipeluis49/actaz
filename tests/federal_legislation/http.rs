use app::models::FederalNorm;
use app::services::federal_legislation::{FixtureLegislationSource, sync_from_source};
use laravel::testing::prelude::*;

use crate::common::agents::setup_firm_and_admin;
use crate::common::members::member_with_permissions;

#[laravel::test]
async fn authenticated_lawyer_can_browse_and_inspect_federal_legislation(app: Application) -> laravel::Result<()> {
    let (_, admin, _) = setup_firm_and_admin().await?;
    sync_from_source(&FixtureLegislationSource::curated())
        .await
        .expect("seed curated");

    let lgpd = FederalNorm::query()
        .filter(FederalNorm::code.eq("LGPD"))
        .first_or_fail()
        .await?;

    let index_res = app
        .get("/erp/juridico/legislacao?q=LGPD&norm_type=lei_ordinaria")
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(&app).await)
        .acting_as(&admin)
        .await;
    index_res.assert_status(200);
    let index_page: serde_json::Value = serde_json::from_str(&index_res.text()).expect("inertia json");
    assert_eq!(index_page["component"], "Erp/Law/Legislation/Index");
    assert_eq!(index_page["props"]["total"], 1);
    assert_eq!(index_page["props"]["norms"][0]["code"], "LGPD");

    let show_res = app
        .get(format!("/erp/juridico/legislacao/{}", lgpd.id))
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(&app).await)
        .acting_as(&admin)
        .await;
    show_res.assert_status(200);
    let show_page: serde_json::Value = serde_json::from_str(&show_res.text()).expect("inertia json");
    assert_eq!(show_page["component"], "Erp/Law/Legislation/Show");
    assert_eq!(show_page["props"]["norm"]["urn"], lgpd.urn);
    assert_eq!(show_page["props"]["articles"].as_array().unwrap().len(), 3);
    assert_eq!(show_page["props"]["articles"][0]["anchor_id"], "art-12");

    let missing_res = app.get("/erp/juridico/legislacao/99999999").acting_as(&admin).await;
    missing_res.assert_status(404);
    Ok(())
}

#[laravel::test]
async fn unauthenticated_and_unauthorized_requests_to_legislation_are_blocked(app: Application) -> laravel::Result<()> {
    let (firm, _, _) = setup_firm_and_admin().await?;
    sync_from_source(&FixtureLegislationSource::curated())
        .await
        .expect("seed curated");
    let lgpd = FederalNorm::query()
        .filter(FederalNorm::code.eq("LGPD"))
        .first_or_fail()
        .await?;

    let unauth_index = app.get("/erp/juridico/legislacao").await;
    unauth_index.assert_status(302);
    let unauth_show = app.get(format!("/erp/juridico/legislacao/{}", lgpd.id)).await;
    unauth_show.assert_status(302);

    let outsider = member_with_permissions(&firm, &["agenda.view"]).await?;
    let forbidden_index = app.get("/erp/juridico/legislacao").acting_as(&outsider).await;
    forbidden_index.assert_status(403);
    let forbidden_show = app
        .get(format!("/erp/juridico/legislacao/{}", lgpd.id))
        .acting_as(&outsider)
        .await;
    forbidden_show.assert_status(403);
    Ok(())
}

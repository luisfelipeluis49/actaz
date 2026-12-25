//! The practice areas on the website (#498).

use app::models::Firm;
use app::support::practice_areas::{PRACTICE_AREAS, practice_area_summary};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use super::{DEMO_HOST, HOST, get, published_firm};
use crate::common::members::{ADMIN_EMAIL, seeded_firm, seeded_user};

/// The areas of the demo firm in the order of its design.
const DEMO_AREAS: [&str; 8] = [
    "direito-empresarial",
    "direito-do-trabalho",
    "direito-tributario",
    "direito-societario",
    "recuperacao-judicial-e-falencia",
    "direito-do-consumidor",
    "direito-imobiliario",
    "direito-administrativo",
];

fn slugs(areas: &[Value]) -> Vec<&str> {
    areas.iter().filter_map(|area| area["slug"].as_str()).collect()
}

/// Every area can be chosen, and the page of each one opens with its definition.
#[laravel::test]
async fn a_firm_publishes_every_area(app: Application) -> laravel::Result<()> {
    let (firm, admin) = (seeded_firm().await?, seeded_user(ADMIN_EMAIL).await?);
    let all: Vec<_> = PRACTICE_AREAS.iter().map(|(slug, _)| *slug).collect();
    let page = app.get("/adm/site-identity").acting_as(&admin).await;
    page.assert_inertia()
        .satisfies("website.area_options", |options: Vec<Value>| slugs(&options) == all);

    let chosen: Vec<_> = all.iter().rev().collect();
    app.put(format!("/adm/site-identity/{}/website", firm.id))
        .acting_as(&admin)
        .json(json!({ "revision": 0, "practice_areas": chosen }))
        .await
        .assert_redirect_to("/adm/site-identity");
    get(&app, DEMO_HOST, "/atuacao")
        .await
        .assert_inertia()
        .satisfies("site.practice_areas", |areas: Vec<Value>| slugs(&areas) == all);
    for (slug, title) in PRACTICE_AREAS {
        get(&app, DEMO_HOST, &format!("/atuacao/{slug}"))
            .await
            .assert_ok()
            .assert_inertia()
            .equals("title", *title)
            .equals("summary", practice_area_summary(slug));
    }
    Ok(())
}

/// The design of the demo firm shows its first areas on the home page, so a save of the phone must not move them.
#[laravel::test]
async fn the_demo_firm_keeps_its_eight_areas_in_their_order(app: Application) -> laravel::Result<()> {
    let (firm, admin) = (seeded_firm().await?, seeded_user(ADMIN_EMAIL).await?);
    let mut sorted = DEMO_AREAS;
    sorted.sort_unstable();
    for _ in 0..2 {
        assert_demo_order(&app).await;
        let revision = Firm::find_or_fail(firm.id)
            .await?
            .public_site_content
            .map(|content| content.revision);
        app.put(format!("/adm/site-identity/{}/website", firm.id))
            .acting_as(&admin)
            .json(json!({ "revision": revision, "phone": "(11) 3456-7890", "practice_areas": sorted }))
            .await
            .assert_redirect_to("/adm/site-identity");
    }
    assert_demo_order(&app).await;
    Ok(())
}

async fn assert_demo_order(app: &Application) {
    get(app, DEMO_HOST, "/")
        .await
        .assert_inertia()
        .satisfies("site.practice_areas", |areas: Vec<Value>| slugs(&areas) == DEMO_AREAS);
}

/// An area that the firm has not chosen has no page.
#[laravel::test]
async fn an_area_without_a_choice_has_no_page(app: Application) -> laravel::Result<()> {
    published_firm().await?;
    get(&app, HOST, "/atuacao/direito-imobiliario").await.assert_ok();
    get(&app, HOST, "/atuacao/direito-penal").await.assert_not_found();
    Ok(())
}

use laravel::testing::prelude::*;

#[laravel::test]
async fn public_sitemap_lists_canonical_site_pages_and_practice_areas(app: Application) {
    let response = app.get("/sitemap.xml").await;
    response
        .assert_ok()
        .assert_header_contains("content-type", "application/xml");

    let body = response.text();
    assert!(body.contains("http://localhost:8000/"));
    assert!(body.contains("/privacidade"));
    assert!(body.contains("/atuacao/direito-tributario"));
}

#[laravel::test]
async fn robots_points_to_sitemap_and_excludes_private_areas(app: Application) {
    let response = app.get("/robots.txt").await;
    response
        .assert_ok()
        .assert_header_contains("content-type", "text/plain");

    let body = response.text();
    println!("{body}");
    assert!(body.contains("Sitemap: http://localhost:8000/sitemap.xml"));
    assert!(body.contains("Disallow: /login"));
    assert!(body.contains("Disallow: /erp"));
    assert!(body.contains("Disallow: /adm"));
}

#[laravel::test]
async fn public_site_pages_receive_canonical_and_structured_metadata(app: Application) {
    let response = app.get("/atuacao/direito-tributario").await;
    response.assert_ok().assert_inertia().component("Site/PracticeArea");

    let body = response.text();
    assert!(body.contains("seo"));
    assert!(body.contains(r#"http:\/\/localhost:8000\/atuacao\/direito-tributario"#));
    assert!(body.contains("LegalService"));
}

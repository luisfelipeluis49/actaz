use app::config::filesystems::PUBLIC_SITE_ASSETS_DISK;
use app::models::{Firm, FirmSiteTheme, User};
use laravel::http::client::Attachment;
use laravel::storage;
use laravel::testing::prelude::*;

use super::{SECOND_HOST, SETTINGS, png_with_metadata, second_firm_with_admin, valid_png_bytes};

#[laravel::test]
async fn logo_upload_enforces_csrf_rejects_svg_and_bad_images_strips_exif_and_isolates_by_host(
    app: Application,
) -> laravel::Result<()> {
    let _disk = storage::fake(PUBLIC_SITE_ASSETS_DISK)?;
    let (second_firm, second_admin) = second_firm_with_admin().await?;

    assert_cross_site_upload_is_csrf_rejected(&app, &second_firm, &second_admin).await;
    // SVG rejected
    assert_logo_invalid(
        &app,
        &second_firm,
        &second_admin,
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>".to_vec(),
        "logo.svg",
    )
    .await;
    // Mismatched MIME / corrupt PNG rejected
    assert_logo_invalid(&app, &second_firm, &second_admin, corrupt_png(), "fake.png").await;
    // Undersized image (<16x16) rejected
    assert_logo_invalid(&app, &second_firm, &second_admin, valid_png_bytes(8, 8), "tiny.png").await;
    // Oversized upload (>2 MiB) rejected
    assert_logo_invalid(
        &app,
        &second_firm,
        &second_admin,
        vec![0u8; 2 * 1024 * 1024 + 10],
        "huge.png",
    )
    .await;

    let stored_theme = store_logo_with_metadata(&app, &second_firm, &second_admin).await?;
    assert_logo_served_to_host(&app, &stored_theme).await;
    assert_theme_isolated_per_host(&app, &second_firm, &second_admin, &stored_theme).await?;

    assert_reset_clears_theme_and_logo(&app, &second_firm, &second_admin).await?;
    Ok(())
}

/// Cross-site CSRF is rejected with 403 and X-CSRF-Error.
async fn assert_cross_site_upload_is_csrf_rejected(app: &Application, firm: &Firm, admin: &User) {
    app.post(format!("{SETTINGS}/{}/theme/logo", firm.id))
        .acting_as(admin)
        .header("sec-fetch-site", "cross-site")
        .form([("theme_revision", "0")])
        .attach("logo", Attachment::from_data(valid_png_bytes(64, 64), "logo.png"))
        .await
        .assert_status(403)
        .assert_header("x-csrf-error", "token-mismatch");
}

/// A same-origin logo upload that must be rejected with a validation error on the `logo` field.
async fn assert_logo_invalid(app: &Application, firm: &Firm, admin: &User, bytes: Vec<u8>, file_name: &str) {
    app.post(format!("{SETTINGS}/{}/theme/logo", firm.id))
        .acting_as(admin)
        .from(SETTINGS)
        .header("sec-fetch-site", "same-origin")
        .form([("theme_revision", "0")])
        .attach("logo", Attachment::from_data(bytes, file_name))
        .await
        .assert_redirect()
        .assert_invalid(&["logo"]);
}

/// A PNG signature followed by a body that is not a real PNG.
fn corrupt_png() -> Vec<u8> {
    let mut fake_png = b"\x89PNG\r\n\x1a\n".to_vec();
    fake_png.extend_from_slice(b"not-a-real-png-body");
    fake_png
}

/// A valid PNG with embedded metadata is accepted, and the stored copy has the metadata stripped and a neutral name.
async fn store_logo_with_metadata(app: &Application, firm: &Firm, admin: &User) -> laravel::Result<FirmSiteTheme> {
    let with_meta = png_with_metadata(64, 64, "SecretGPSLat-23.5505");
    assert!(with_meta.windows(b"SecretGPSLat".len()).any(|w| w == b"SecretGPSLat"));

    app.post(format!("{SETTINGS}/{}/theme/logo", firm.id))
        .acting_as(admin)
        .from(SETTINGS)
        .header("sec-fetch-site", "same-origin")
        .form([("theme_revision", "0")])
        .attach("logo", Attachment::from_data(with_meta, "original-secret-name.png"))
        .await
        .assert_redirect_back_without_errors();

    let stored_theme = FirmSiteTheme::query()
        .filter(FirmSiteTheme::firm_id.eq(firm.id))
        .first_or_fail()
        .await?;
    let logo_path = stored_theme.logo_path.as_deref().unwrap();
    assert!(!logo_path.contains("original-secret-name"));
    let stored_bytes = storage::disk(PUBLIC_SITE_ASSETS_DISK)?.get(logo_path).await?;
    assert!(
        !stored_bytes
            .windows(b"SecretGPSLat".len())
            .any(|w| w == b"SecretGPSLat")
    );
    Ok(stored_theme)
}

/// Host-scoped public serving returns the stripped PNG for the second firm's host, with an immutable cache only
/// for the matching `?v=`; the default host has no custom logo.
async fn assert_logo_served_to_host(app: &Application, stored_theme: &FirmSiteTheme) {
    app.get(format!("/site-assets/logo?v={}", stored_theme.revision))
        .header("Host", SECOND_HOST)
        .await
        .assert_ok()
        .assert_header_contains("content-type", "image/png")
        .assert_header_contains("vary", "Host")
        .assert_header_contains("cache-control", "immutable");

    // Mismatched ?v= does not get immutable cache header
    app.get(format!("/site-assets/logo?v={}", stored_theme.revision + 99))
        .header("Host", SECOND_HOST)
        .await
        .assert_ok()
        .assert_header("cache-control", "public, max-age=3600");

    // Default host has no custom logo -> 404
    app.get("/site-assets/logo").await.assert_status(404);
}

/// Saves a theme for the second firm and checks that the SSR/Inertia props are isolated per host.
async fn assert_theme_isolated_per_host(
    app: &Application,
    firm: &Firm,
    admin: &User,
    stored_theme: &FirmSiteTheme,
) -> laravel::Result<()> {
    app.put(format!("{SETTINGS}/{}/theme", firm.id))
        .acting_as(admin)
        .from(SETTINGS)
        .form([
            ("palette_key", "forest_ochre"),
            ("font_pair_key", "cormorant_inter"),
            ("theme_revision", &stored_theme.revision.to_string()),
        ])
        .await
        .assert_redirect_back_without_errors();

    let second_site = app.get("/").header("Host", SECOND_HOST).await;
    second_site
        .assert_ok()
        .assert_inertia()
        .component("Site/Firm/Home")
        .equals("siteTheme.palette_key", "forest_ochre")
        .equals("siteTheme.colors.primary", "#1a332a")
        .equals("siteTheme.font_pair_key", "cormorant_inter");
    let second_body = second_site.text();
    assert!(second_body.contains("#1a332a"));
    assert!(second_body.contains("Cormorant Garamond"));

    let default_site = app.get("/").await;
    default_site
        .assert_ok()
        .assert_inertia()
        .component("Site/Home")
        .equals("siteTheme.palette_key", "default")
        .equals("siteTheme.colors.primary", "#1e2e45");
    assert!(!default_site.text().contains("#1a332a"));
    Ok(())
}

/// Reset to default clears the theme and deletes the logo.
async fn assert_reset_clears_theme_and_logo(app: &Application, firm: &Firm, admin: &User) -> laravel::Result<()> {
    let current_rev = FirmSiteTheme::query()
        .filter(FirmSiteTheme::firm_id.eq(firm.id))
        .first_or_fail()
        .await?
        .revision;
    app.post(format!("{SETTINGS}/{}/theme/reset", firm.id))
        .acting_as(admin)
        .from(SETTINGS)
        .form([("theme_revision", &current_rev.to_string())])
        .await
        .assert_redirect_back_without_errors();

    app.get("/site-assets/logo")
        .header("Host", SECOND_HOST)
        .await
        .assert_status(404);
    Ok(())
}

/// Drift guard: `resources/js/lib/error-message.js` (used by `resources/js/pages/Error.tsx`) matches a 403 on this exact
/// framework message to show the session-expired text. Update both together.
#[test]
fn csrf_token_mismatch_message_matches_the_frontend_error_page() {
    let message = laravel::http::middleware::TokenMismatch.to_string();
    assert_eq!(message, "CSRF token mismatch.");

    let frontend = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/resources/js/lib/error-message.js"
    ))
    .expect("error-message.js is readable");
    assert!(frontend.contains(&format!("CSRF_MISMATCH_MESSAGE = '{message}'")));
}

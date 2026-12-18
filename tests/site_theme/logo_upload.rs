use app::config::filesystems::PUBLIC_SITE_ASSETS_DISK;
use app::models::FirmSiteTheme;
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

    // Cross-site CSRF rejected with 403 and X-CSRF-Error
    app.post(format!("{SETTINGS}/{}/theme/logo", second_firm.id))
        .acting_as(&second_admin)
        .header("sec-fetch-site", "cross-site")
        .form([("theme_revision", "0")])
        .attach("logo", Attachment::from_data(valid_png_bytes(64, 64), "logo.png"))
        .await
        .assert_status(403)
        .assert_header("x-csrf-error", "token-mismatch");

    // SVG rejected
    app.post(format!("{SETTINGS}/{}/theme/logo", second_firm.id))
        .acting_as(&second_admin)
        .from(SETTINGS)
        .header("sec-fetch-site", "same-origin")
        .form([("theme_revision", "0")])
        .attach(
            "logo",
            Attachment::from_data(b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>".to_vec(), "logo.svg"),
        )
        .await
        .assert_redirect()
        .assert_invalid(&["logo"]);

    // Mismatched MIME / corrupt PNG rejected
    let mut fake_png = b"\x89PNG\r\n\x1a\n".to_vec();
    fake_png.extend_from_slice(b"not-a-real-png-body");
    app.post(format!("{SETTINGS}/{}/theme/logo", second_firm.id))
        .acting_as(&second_admin)
        .from(SETTINGS)
        .header("sec-fetch-site", "same-origin")
        .form([("theme_revision", "0")])
        .attach("logo", Attachment::from_data(fake_png, "fake.png"))
        .await
        .assert_redirect()
        .assert_invalid(&["logo"]);

    // Undersized image (<16x16) rejected
    app.post(format!("{SETTINGS}/{}/theme/logo", second_firm.id))
        .acting_as(&second_admin)
        .from(SETTINGS)
        .header("sec-fetch-site", "same-origin")
        .form([("theme_revision", "0")])
        .attach("logo", Attachment::from_data(valid_png_bytes(8, 8), "tiny.png"))
        .await
        .assert_redirect()
        .assert_invalid(&["logo"]);

    // Oversized upload (>2 MiB) rejected
    let too_big = vec![0u8; 2 * 1024 * 1024 + 10];
    app.post(format!("{SETTINGS}/{}/theme/logo", second_firm.id))
        .acting_as(&second_admin)
        .from(SETTINGS)
        .header("sec-fetch-site", "same-origin")
        .form([("theme_revision", "0")])
        .attach("logo", Attachment::from_data(too_big, "huge.png"))
        .await
        .assert_redirect()
        .assert_invalid(&["logo"]);

    // Valid PNG with embedded metadata succeeds and strips metadata
    let with_meta = png_with_metadata(64, 64, "SecretGPSLat-23.5505");
    assert!(with_meta.windows(b"SecretGPSLat".len()).any(|w| w == b"SecretGPSLat"));

    app.post(format!("{SETTINGS}/{}/theme/logo", second_firm.id))
        .acting_as(&second_admin)
        .from(SETTINGS)
        .header("sec-fetch-site", "same-origin")
        .form([("theme_revision", "0")])
        .attach("logo", Attachment::from_data(with_meta, "original-secret-name.png"))
        .await
        .assert_redirect_back_without_errors();

    let stored_theme = FirmSiteTheme::query()
        .filter(FirmSiteTheme::firm_id.eq(second_firm.id))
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

    // Host-scoped public serving returns stripped PNG for second firm's host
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

    // Save theme for second firm and verify SSR/Inertia props are isolated per host
    app.put(format!("{SETTINGS}/{}/theme", second_firm.id))
        .acting_as(&second_admin)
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
        .component("Site/Home")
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

    // Reset to default clears theme and deletes logo
    let current_rev = FirmSiteTheme::query()
        .filter(FirmSiteTheme::firm_id.eq(second_firm.id))
        .first_or_fail()
        .await?
        .revision;
    app.post(format!("{SETTINGS}/{}/theme/reset", second_firm.id))
        .acting_as(&second_admin)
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

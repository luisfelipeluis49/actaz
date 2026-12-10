use std::io::Cursor;

use app::config::filesystems::PUBLIC_SITE_ASSETS_DISK;
use app::models::{Firm, FirmSiteTheme, FirmUser, Profile, User};
use app::seeders;
use app::services::site_theme::ResolvedSiteTheme;
use image::{ImageBuffer, ImageFormat, Rgba};
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::json;

const SETTINGS: &str = "/adm/site-identity";
const SECOND_HOST: &str = "tema-segundo.example.test";

async fn demo_firm() -> laravel::Result<Firm> {
    Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await
}

async fn demo_admin() -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await
}

async fn non_admin_lawyer() -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first_or_fail()
        .await
}

async fn second_firm_with_admin() -> laravel::Result<(Firm, User)> {
    let firm = create!(Firm::factory() {
        name: "Segundo Escritório",
        domain: Some(SECOND_HOST.to_owned()),
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    let user = create!(User::factory() {
        email: "admin-segundo@example.test",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: user.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;
    Ok((firm, user))
}

fn valid_png_bytes(width: u32, height: u32) -> Vec<u8> {
    let img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_pixel(width, height, Rgba([30, 46, 69, 255]));
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png).unwrap();
    out
}

/// Inserts a PNG `tEXt` chunk before `IEND` to simulate embedded metadata that must be stripped.
fn png_with_metadata(width: u32, height: u32, secret_text: &str) -> Vec<u8> {
    let base = valid_png_bytes(width, height);
    let iend_offset = base.len() - 12;
    let mut payload = b"GPSInfo\0".to_vec();
    payload.extend_from_slice(secret_text.as_bytes());
    let len = (payload.len() as u32).to_be_bytes();
    let mut chunk = Vec::new();
    chunk.extend_from_slice(&len);
    chunk.extend_from_slice(b"tEXt");
    chunk.extend_from_slice(&payload);
    let crc = crc32(b"tEXt", &payload);
    chunk.extend_from_slice(&crc.to_be_bytes());

    let mut out = Vec::with_capacity(base.len() + chunk.len());
    out.extend_from_slice(&base[..iend_offset]);
    out.extend_from_slice(&chunk);
    out.extend_from_slice(&base[iend_offset..]);
    out
}

fn crc32(kind: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in kind.iter().chain(data.iter()) {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

#[laravel::test]
async fn default_theme_snapshot_is_unchanged_and_admin_page_has_security_headers(
    app: Application,
) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let admin = demo_admin().await?;

    let public_res = app.get("/").await;
    public_res
        .assert_ok()
        .assert_inertia()
        .component("Site/Home")
        .equals("siteTheme.palette_key", "default")
        .equals("siteTheme.colors.primary", "#1e2e45")
        .equals("siteTheme.colors.primary_deep", "#172435")
        .equals("siteTheme.colors.accent", "#9a9162")
        .equals("siteTheme.colors.accent_on_primary", "#9e9566")
        .equals("siteTheme.colors.surface", "#e8e9e1")
        .equals("siteTheme.colors.text", "#3a3a38")
        .equals("siteTheme.colors.text_strong", "#1a1a1a")
        .equals("siteTheme.colors.field", "#022a3a")
        .equals("siteTheme.colors.muted", "#777777")
        .equals("siteTheme.font_pair_key", "dm_serif_dm_sans");

    let defaults = ResolvedSiteTheme::default_theme();
    assert_eq!(defaults.colors.primary, "#1e2e45");

    let admin_res = app.get(SETTINGS).acting_as(&admin).await;
    admin_res
        .assert_ok()
        .assert_header_contains("cache-control", "private")
        .assert_header_contains("cache-control", "no-store")
        .assert_inertia()
        .component("Erp/Adm/SiteIdentity")
        .has("theme")
        .has("theme_presets")
        .has("font_pair_presets");

    let body = admin_res.text();
    assert!(body.contains("encryptHistory"));
    Ok(())
}

#[laravel::test]
async fn non_admin_cannot_manage_theme_and_cross_firm_returns_404(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let _disk = storage::fake(PUBLIC_SITE_ASSETS_DISK)?;
    let firm = demo_firm().await?;
    let lawyer = non_admin_lawyer().await?;
    let (other_firm, other_admin) = second_firm_with_admin().await?;

    app.put(format!("{SETTINGS}/{}/theme", firm.id))
        .acting_as(&lawyer)
        .json(json!({
            "palette_key": "forest_ochre",
            "font_pair_key": "instrument",
            "theme_revision": 0,
        }))
        .await
        .assert_forbidden();

    app.post(format!("{SETTINGS}/{}/theme/reset", firm.id))
        .acting_as(&lawyer)
        .json(json!({ "theme_revision": 0 }))
        .await
        .assert_forbidden();

    app.post(format!("{SETTINGS}/{}/theme/logo", firm.id))
        .acting_as(&lawyer)
        .header("sec-fetch-site", "same-origin")
        .form([("theme_revision", "0")])
        .attach("logo", Attachment::from_data(valid_png_bytes(64, 64), "logo.png"))
        .await
        .assert_forbidden();

    // Cross-firm writes and reads return 404
    app.put(format!("{SETTINGS}/{}/theme", firm.id))
        .acting_as(&other_admin)
        .json(json!({
            "palette_key": "forest_ochre",
            "font_pair_key": "instrument",
            "theme_revision": 0,
        }))
        .await
        .assert_status(404);

    app.post(format!("{SETTINGS}/{}/theme/reset", firm.id))
        .acting_as(&other_admin)
        .json(json!({ "theme_revision": 0 }))
        .await
        .assert_status(404);

    app.post(format!("{SETTINGS}/{}/theme/logo", firm.id))
        .acting_as(&other_admin)
        .header("sec-fetch-site", "same-origin")
        .form([("theme_revision", "0")])
        .attach("logo", Attachment::from_data(valid_png_bytes(64, 64), "logo.png"))
        .await
        .assert_status(404);

    app.get(format!("{SETTINGS}/{}/theme/logo", firm.id))
        .acting_as(&other_admin)
        .await
        .assert_status(404);

    assert!(
        FirmSiteTheme::query()
            .filter(FirmSiteTheme::firm_id.eq(other_firm.id))
            .first()
            .await?
            .is_none()
    );
    Ok(())
}

#[laravel::test]
async fn validation_rejects_bad_contrast_invalid_hex_keys_and_stale_revision(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let firm = demo_firm().await?;
    let admin = demo_admin().await?;

    // Invalid preset key
    app.put(format!("{SETTINGS}/{}/theme", firm.id))
        .acting_as(&admin)
        .from(SETTINGS)
        .form([
            ("palette_key", "nonexistent"),
            ("font_pair_key", "dm_serif_dm_sans"),
            ("theme_revision", "0"),
        ])
        .await
        .assert_redirect()
        .assert_invalid(&["palette_key"]);

    // Invalid font key
    app.put(format!("{SETTINGS}/{}/theme", firm.id))
        .acting_as(&admin)
        .from(SETTINGS)
        .form([
            ("palette_key", "forest_ochre"),
            ("font_pair_key", "comic_sans"),
            ("theme_revision", "0"),
        ])
        .await
        .assert_redirect()
        .assert_invalid(&["font_pair_key"]);

    // CSS injection in hex color
    app.put(format!("{SETTINGS}/{}/theme", firm.id))
        .acting_as(&admin)
        .from(SETTINGS)
        .form([
            ("palette_key", "custom"),
            ("font_pair_key", "dm_serif_dm_sans"),
            ("primary_color", "#1e2e45; background: url(evil)"),
            ("accent_color", "#7a6830"),
            ("surface_color", "#ffffff"),
            ("text_color", "#1a1a1a"),
            ("theme_revision", "0"),
        ])
        .await
        .assert_redirect()
        .assert_invalid(&["primary_color"]);

    // Low contrast: light text on white surface
    app.put(format!("{SETTINGS}/{}/theme", firm.id))
        .acting_as(&admin)
        .from(SETTINGS)
        .form([
            ("palette_key", "custom"),
            ("font_pair_key", "dm_serif_dm_sans"),
            ("primary_color", "#1e2e45"),
            ("accent_color", "#7a6830"),
            ("surface_color", "#ffffff"),
            ("text_color", "#cccccc"),
            ("theme_revision", "0"),
        ])
        .await
        .assert_redirect()
        .assert_invalid(&["text_color"]);

    // Low contrast: light primary with white text
    app.put(format!("{SETTINGS}/{}/theme", firm.id))
        .acting_as(&admin)
        .from(SETTINGS)
        .form([
            ("palette_key", "custom"),
            ("font_pair_key", "dm_serif_dm_sans"),
            ("primary_color", "#f0f0f0"),
            ("accent_color", "#7a6830"),
            ("surface_color", "#ffffff"),
            ("text_color", "#1a1a1a"),
            ("theme_revision", "0"),
        ])
        .await
        .assert_redirect()
        .assert_invalid(&["primary_color"]);

    // Low contrast: accent on surface
    app.put(format!("{SETTINGS}/{}/theme", firm.id))
        .acting_as(&admin)
        .from(SETTINGS)
        .form([
            ("palette_key", "custom"),
            ("font_pair_key", "dm_serif_dm_sans"),
            ("primary_color", "#1e2e45"),
            ("accent_color", "#eeeeee"),
            ("surface_color", "#ffffff"),
            ("text_color", "#1a1a1a"),
            ("theme_revision", "0"),
        ])
        .await
        .assert_redirect()
        .assert_invalid(&["accent_color"]);

    // Low contrast: dark accent on light surface (passes >= 3.0 on surface, fails text_strong on accent >= 4.5)
    app.put(format!("{SETTINGS}/{}/theme", firm.id))
        .acting_as(&admin)
        .from(SETTINGS)
        .form([
            ("palette_key", "custom"),
            ("font_pair_key", "dm_serif_dm_sans"),
            ("primary_color", "#1e2e45"),
            ("accent_color", "#3a3a38"),
            ("surface_color", "#ffffff"),
            ("text_color", "#1a1a1a"),
            ("theme_revision", "0"),
        ])
        .await
        .assert_redirect()
        .assert_invalid(&["accent_color"]);

    // Valid save increments revision and records who/when
    app.put(format!("{SETTINGS}/{}/theme", firm.id))
        .acting_as(&admin)
        .from(SETTINGS)
        .form([
            ("palette_key", "forest_ochre"),
            ("font_pair_key", "playfair_source_sans"),
            ("theme_revision", "0"),
        ])
        .await
        .assert_redirect_back_without_errors();

    let saved = FirmSiteTheme::query()
        .filter(FirmSiteTheme::firm_id.eq(firm.id))
        .first_or_fail()
        .await?;
    assert_eq!(saved.revision, 1);
    assert_eq!(saved.updated_by, Some(admin.id));
    assert!(saved.updated_on.is_some());

    // Stale revision rejected
    app.put(format!("{SETTINGS}/{}/theme", firm.id))
        .acting_as(&admin)
        .from(SETTINGS)
        .form([
            ("palette_key", "charcoal_sage"),
            ("font_pair_key", "instrument"),
            ("theme_revision", "0"),
        ])
        .await
        .assert_redirect()
        .assert_invalid(&["theme_revision"]);
    Ok(())
}

#[laravel::test]
async fn logo_upload_enforces_csrf_rejects_svg_and_bad_images_strips_exif_and_isolates_by_host(
    app: Application,
) -> laravel::Result<()> {
    app.seed(seeders::database).await;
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

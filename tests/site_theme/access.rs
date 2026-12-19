use app::config::filesystems::PUBLIC_SITE_ASSETS_DISK;
use app::models::{Firm, FirmSiteTheme, User};
use app::services::site_theme::ResolvedSiteTheme;
use laravel::http::client::Attachment;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{SETTINGS, second_firm_with_admin, valid_png_bytes};
use crate::common::members::{ADMIN_EMAIL, LAWYER_EMAIL, seeded_firm, seeded_user};

#[laravel::test]
async fn default_theme_snapshot_is_unchanged_and_admin_page_has_security_headers(
    app: Application,
) -> laravel::Result<()> {
    let admin = seeded_user(ADMIN_EMAIL).await?;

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
    let _disk = storage::fake(PUBLIC_SITE_ASSETS_DISK)?;
    let firm = seeded_firm().await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;
    let (other_firm, other_admin) = second_firm_with_admin().await?;

    assert_non_admin_forbidden(&app, &firm, &lawyer).await;
    assert_cross_firm_not_found(&app, &firm, &other_admin).await;

    assert!(
        FirmSiteTheme::query()
            .filter(FirmSiteTheme::firm_id.eq(other_firm.id))
            .first()
            .await?
            .is_none()
    );
    Ok(())
}

/// A lawyer without the admin permission is forbidden from saving, resetting or uploading the theme.
async fn assert_non_admin_forbidden(app: &Application, firm: &Firm, lawyer: &User) {
    app.put(format!("{SETTINGS}/{}/theme", firm.id))
        .acting_as(lawyer)
        .json(json!({
            "palette_key": "forest_ochre",
            "font_pair_key": "instrument",
            "theme_revision": 0,
        }))
        .await
        .assert_forbidden();

    app.post(format!("{SETTINGS}/{}/theme/reset", firm.id))
        .acting_as(lawyer)
        .json(json!({ "theme_revision": 0 }))
        .await
        .assert_forbidden();

    app.post(format!("{SETTINGS}/{}/theme/logo", firm.id))
        .acting_as(lawyer)
        .header("sec-fetch-site", "same-origin")
        .form([("theme_revision", "0")])
        .attach("logo", Attachment::from_data(valid_png_bytes(64, 64), "logo.png"))
        .await
        .assert_forbidden();
}

/// Another firm's administrator gets 404 on every write and read of this firm's theme.
async fn assert_cross_firm_not_found(app: &Application, firm: &Firm, other_admin: &User) {
    app.put(format!("{SETTINGS}/{}/theme", firm.id))
        .acting_as(other_admin)
        .json(json!({
            "palette_key": "forest_ochre",
            "font_pair_key": "instrument",
            "theme_revision": 0,
        }))
        .await
        .assert_status(404);

    app.post(format!("{SETTINGS}/{}/theme/reset", firm.id))
        .acting_as(other_admin)
        .json(json!({ "theme_revision": 0 }))
        .await
        .assert_status(404);

    app.post(format!("{SETTINGS}/{}/theme/logo", firm.id))
        .acting_as(other_admin)
        .header("sec-fetch-site", "same-origin")
        .form([("theme_revision", "0")])
        .attach("logo", Attachment::from_data(valid_png_bytes(64, 64), "logo.png"))
        .await
        .assert_status(404);

    app.get(format!("{SETTINGS}/{}/theme/logo", firm.id))
        .acting_as(other_admin)
        .await
        .assert_status(404);
}

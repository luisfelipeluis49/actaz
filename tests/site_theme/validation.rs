use app::models::{Firm, FirmSiteTheme, User};
use laravel::testing::prelude::*;

use super::SETTINGS;
use crate::common::members::{ADMIN_EMAIL, seeded_firm, seeded_user};

#[laravel::test]
async fn validation_rejects_bad_contrast_invalid_hex_keys_and_stale_revision(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;

    assert_unknown_keys_refused(&app, &firm, &admin).await;
    assert_css_injection_refused(&app, &firm, &admin).await;
    assert_low_text_contrast_refused(&app, &firm, &admin).await;
    assert_low_accent_contrast_refused(&app, &firm, &admin).await;
    assert_valid_save_records_revision(&app, &firm, &admin).await?;
    assert_stale_revision_refused(&app, &firm, &admin).await;
    Ok(())
}

/// A save sent to the theme endpoint is refused with a redirect and a validation error on `field`.
async fn assert_theme_refused(app: &Application, firm: &Firm, admin: &User, fields: Vec<(&str, &str)>, field: &str) {
    app.put(format!("{SETTINGS}/{}/theme", firm.id))
        .acting_as(admin)
        .from(SETTINGS)
        .form(fields)
        .await
        .assert_redirect()
        .assert_invalid(&[field]);
}

/// Unknown preset and font keys are refused.
async fn assert_unknown_keys_refused(app: &Application, firm: &Firm, admin: &User) {
    assert_theme_refused(
        app,
        firm,
        admin,
        vec![
            ("palette_key", "nonexistent"),
            ("font_pair_key", "dm_serif_dm_sans"),
            ("theme_revision", "0"),
        ],
        "palette_key",
    )
    .await;
    assert_theme_refused(
        app,
        firm,
        admin,
        vec![
            ("palette_key", "forest_ochre"),
            ("font_pair_key", "comic_sans"),
            ("theme_revision", "0"),
        ],
        "font_pair_key",
    )
    .await;
}

/// CSS injection in a hex colour is refused.
async fn assert_css_injection_refused(app: &Application, firm: &Firm, admin: &User) {
    assert_theme_refused(
        app,
        firm,
        admin,
        vec![
            ("palette_key", "custom"),
            ("font_pair_key", "dm_serif_dm_sans"),
            ("primary_color", "#1e2e45; background: url(evil)"),
            ("accent_color", "#7a6830"),
            ("surface_color", "#ffffff"),
            ("text_color", "#1a1a1a"),
            ("theme_revision", "0"),
        ],
        "primary_color",
    )
    .await;
}

/// Light text on a white surface, and a light primary with white-on-primary text, are refused.
async fn assert_low_text_contrast_refused(app: &Application, firm: &Firm, admin: &User) {
    assert_theme_refused(
        app,
        firm,
        admin,
        vec![
            ("palette_key", "custom"),
            ("font_pair_key", "dm_serif_dm_sans"),
            ("primary_color", "#1e2e45"),
            ("accent_color", "#7a6830"),
            ("surface_color", "#ffffff"),
            ("text_color", "#cccccc"),
            ("theme_revision", "0"),
        ],
        "text_color",
    )
    .await;
    assert_theme_refused(
        app,
        firm,
        admin,
        vec![
            ("palette_key", "custom"),
            ("font_pair_key", "dm_serif_dm_sans"),
            ("primary_color", "#f0f0f0"),
            ("accent_color", "#7a6830"),
            ("surface_color", "#ffffff"),
            ("text_color", "#1a1a1a"),
            ("theme_revision", "0"),
        ],
        "primary_color",
    )
    .await;
}

/// An accent that is too light on the surface, and a dark accent that fails text-on-accent, are refused.
async fn assert_low_accent_contrast_refused(app: &Application, firm: &Firm, admin: &User) {
    assert_theme_refused(
        app,
        firm,
        admin,
        vec![
            ("palette_key", "custom"),
            ("font_pair_key", "dm_serif_dm_sans"),
            ("primary_color", "#1e2e45"),
            ("accent_color", "#eeeeee"),
            ("surface_color", "#ffffff"),
            ("text_color", "#1a1a1a"),
            ("theme_revision", "0"),
        ],
        "accent_color",
    )
    .await;
    // Dark accent on light surface (passes >= 3.0 on surface, fails text_strong on accent >= 4.5)
    assert_theme_refused(
        app,
        firm,
        admin,
        vec![
            ("palette_key", "custom"),
            ("font_pair_key", "dm_serif_dm_sans"),
            ("primary_color", "#1e2e45"),
            ("accent_color", "#3a3a38"),
            ("surface_color", "#ffffff"),
            ("text_color", "#1a1a1a"),
            ("theme_revision", "0"),
        ],
        "accent_color",
    )
    .await;
}

/// A valid save increments the revision and records who saved it and when.
async fn assert_valid_save_records_revision(app: &Application, firm: &Firm, admin: &User) -> laravel::Result<()> {
    app.put(format!("{SETTINGS}/{}/theme", firm.id))
        .acting_as(admin)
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
    Ok(())
}

/// A save against an outdated revision is refused.
async fn assert_stale_revision_refused(app: &Application, firm: &Firm, admin: &User) {
    assert_theme_refused(
        app,
        firm,
        admin,
        vec![
            ("palette_key", "charcoal_sage"),
            ("font_pair_key", "instrument"),
            ("theme_revision", "0"),
        ],
        "theme_revision",
    )
    .await;
}

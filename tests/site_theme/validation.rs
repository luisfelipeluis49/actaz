use app::models::FirmSiteTheme;
use laravel::testing::prelude::*;

use super::SETTINGS;
use crate::common::members::{ADMIN_EMAIL, seeded_firm, seeded_user};

#[laravel::test]
async fn validation_rejects_bad_contrast_invalid_hex_keys_and_stale_revision(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;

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

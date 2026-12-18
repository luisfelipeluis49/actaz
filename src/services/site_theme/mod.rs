//! Multi-tenant website theming (#63, ADR 0059).
//!
//! Resolves firm-scoped palette tokens, self-hosted font pairs, and public logo/favicon
//! URLs, with deterministic WCAG 2.1 AA contrast validation and EXIF-stripping image re-encoding.

mod assets;
mod colors;
mod presets;
mod resolved;

pub use assets::*;
pub use colors::*;
pub use presets::*;
pub use resolved::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_theme_matches_figma_tokens() {
        let theme = ResolvedSiteTheme::default_theme();
        assert_eq!(theme.colors.primary, "#1e2e45");
        assert_eq!(theme.colors.primary_deep, "#172435");
        assert_eq!(theme.colors.accent, "#9a9162");
        assert_eq!(theme.colors.accent_on_primary, "#9e9566");
        assert_eq!(theme.colors.surface, "#e8e9e1");
        assert_eq!(theme.colors.text, "#3a3a38");
        assert_eq!(theme.colors.text_strong, "#1a1a1a");
        assert_eq!(theme.colors.field, "#022a3a");
        assert_eq!(theme.colors.muted, "#777777");
        assert_eq!(theme.font_pair_key, "dm_serif_dm_sans");
    }

    #[test]
    fn all_non_default_presets_pass_wcag_aa_contrast() {
        for preset in PALETTE_PRESETS.iter().filter(|p| p.key != "default") {
            let primary = parse_hex_rgb(preset.colors.primary).unwrap();
            let accent = parse_hex_rgb(preset.colors.accent).unwrap();
            let surface = parse_hex_rgb(preset.colors.surface).unwrap();
            let text = parse_hex_rgb(preset.colors.text).unwrap();
            let text_strong = parse_hex_rgb(preset.colors.text_strong).unwrap();
            let accent_on_primary = parse_hex_rgb(preset.colors.accent_on_primary).unwrap();

            assert!(
                contrast_ratio(text, surface) >= 4.5,
                "preset {} text on surface failed",
                preset.key
            );
            assert!(
                contrast_ratio((255, 255, 255), primary) >= 4.5,
                "preset {} white on primary failed",
                preset.key
            );
            assert!(
                contrast_ratio(accent, surface) >= 3.0,
                "preset {} accent on surface failed",
                preset.key
            );
            assert!(
                contrast_ratio(text_strong, accent) >= 4.5,
                "preset {} text_strong on accent failed",
                preset.key
            );
            assert!(
                contrast_ratio(accent_on_primary, primary) >= 4.5,
                "preset {} accent_on_primary on primary failed",
                preset.key
            );
        }
    }

    #[test]
    fn custom_hex_validation_rejects_css_injection_and_low_contrast() {
        assert!(normalize_hex("#1e2e45; background: url(x)").is_none());
        assert!(normalize_hex("red").is_none());
        assert!(normalize_hex("#fff").is_none());
        assert_eq!(normalize_hex(" #1E2E45 ").as_deref(), Some("#1e2e45"));

        // Low contrast text on surface
        let err = validate_theme_colors(
            "custom",
            Some("#1e2e45"),
            Some("#7a6830"),
            Some("#ffffff"),
            Some("#cccccc"),
        );
        assert!(err.is_err());

        // Low contrast white on primary
        let err = validate_theme_colors(
            "custom",
            Some("#eeeeee"),
            Some("#7a6830"),
            Some("#ffffff"),
            Some("#1a1a1a"),
        );
        assert!(err.is_err());

        // Low contrast accent on surface
        let err = validate_theme_colors(
            "custom",
            Some("#1e2e45"),
            Some("#eeeeee"),
            Some("#ffffff"),
            Some("#1a1a1a"),
        );
        assert!(err.is_err());

        // Low contrast: dark accent on light surface (passes >= 3.0 on surface, fails text_strong on accent >= 4.5)
        let err = validate_theme_colors(
            "custom",
            Some("#1e2e45"),
            Some("#3a3a38"),
            Some("#ffffff"),
            Some("#1a1a1a"),
        );
        assert!(err.is_err());
    }

    #[test]
    fn decompression_bomb_png_is_rejected_before_pixel_allocation() {
        // Tiny crafted PNG whose IHDR declares 50000x50000 (~10 GB RGBA buffer if decoded).
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&50_000u32.to_be_bytes());
        ihdr.extend_from_slice(&50_000u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&(ihdr.len() as u32).to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&ihdr);
        png.extend_from_slice(&[0, 0, 0, 0]);

        let err = sanitize_image_upload(&png, AssetKind::Logo);
        assert!(err.is_err());
    }
}

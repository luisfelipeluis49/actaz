//! Multi-tenant website theming (#63, ADR 0059).
//!
//! Resolves firm-scoped palette tokens, self-hosted font pairs, and public logo/favicon
//! URLs, with deterministic WCAG 2.1 AA contrast validation and EXIF-stripping image re-encoding.

use std::io::Cursor;

use image::{GenericImageView, ImageFormat, ImageReader, Limits};
use laravel::db::AnyTransaction;
use laravel::storage;
use serde::Serialize;
use uuid::Uuid;

use crate::config::filesystems::PUBLIC_SITE_ASSETS_DISK;
use crate::models::{Firm, FirmSiteTheme};
use crate::services::crm_funnel::field_error;
use crate::support::i18n::*;

pub const MAX_LOGO_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_FAVICON_BYTES: usize = 512 * 1024;
const MIN_IMAGE_DIM: u32 = 16;
const MAX_LOGO_DIM: u32 = 2048;
const MAX_FAVICON_DIM: u32 = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetKind {
    Logo,
    Favicon,
}

impl AssetKind {
    pub fn field_name(self) -> &'static str {
        match self {
            Self::Logo => "logo",
            Self::Favicon => "favicon",
        }
    }

    pub fn max_bytes(self) -> usize {
        match self {
            Self::Logo => MAX_LOGO_BYTES,
            Self::Favicon => MAX_FAVICON_BYTES,
        }
    }

    pub fn max_dim(self) -> u32 {
        match self {
            Self::Logo => MAX_LOGO_DIM,
            Self::Favicon => MAX_FAVICON_DIM,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ThemeColors {
    pub primary: String,
    pub primary_deep: String,
    pub accent: String,
    pub accent_on_primary: String,
    pub surface: String,
    pub text: String,
    pub text_strong: String,
    pub field: String,
    pub muted: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PalettePreset {
    pub key: &'static str,
    pub label: &'static str,
    pub colors: ThemeColorsJson,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ThemeColorsJson {
    pub primary: &'static str,
    pub primary_deep: &'static str,
    pub accent: &'static str,
    pub accent_on_primary: &'static str,
    pub surface: &'static str,
    pub text: &'static str,
    pub text_strong: &'static str,
    pub field: &'static str,
    pub muted: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FontPairPreset {
    pub key: &'static str,
    pub label: &'static str,
    pub display: &'static str,
    pub body: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ResolvedSiteTheme {
    pub palette_key: String,
    pub colors: ThemeColors,
    pub font_pair_key: String,
    pub font_display: String,
    pub font_body: String,
    pub logo_url: Option<String>,
    pub logo_width: Option<i32>,
    pub logo_height: Option<i32>,
    pub favicon_url: Option<String>,
    pub revision: i64,
    pub updated_on: Option<String>,
}

pub const DEFAULT_PALETTE_KEY: &str = "default";
pub const CUSTOM_PALETTE_KEY: &str = "custom";
pub const DEFAULT_FONT_PAIR_KEY: &str = "dm_serif_dm_sans";

pub const PALETTE_PRESETS: &[PalettePreset] = &[
    PalettePreset {
        key: "default",
        label: "Clássico (Marinho & Dourado)",
        colors: ThemeColorsJson {
            primary: "#1e2e45",
            primary_deep: "#172435",
            accent: "#9a9162",
            accent_on_primary: "#9e9566",
            surface: "#e8e9e1",
            text: "#3a3a38",
            text_strong: "#1a1a1a",
            field: "#022a3a",
            muted: "#777777",
        },
    },
    PalettePreset {
        key: "forest_ochre",
        label: "Verde Musgo & Ocre",
        colors: ThemeColorsJson {
            primary: "#1a332a",
            primary_deep: "#12241d",
            accent: "#9e7c38",
            accent_on_primary: "#b89958",
            surface: "#f2f2ec",
            text: "#2f3330",
            text_strong: "#141715",
            field: "#152922",
            muted: "#5f6660",
        },
    },
    PalettePreset {
        key: "burgundy_ivory",
        label: "Bordô & Marfim",
        colors: ThemeColorsJson {
            primary: "#421c24",
            primary_deep: "#2e1218",
            accent: "#a37c36",
            accent_on_primary: "#c49f5e",
            surface: "#f7f4ef",
            text: "#362e30",
            text_strong: "#1a1415",
            field: "#36171d",
            muted: "#695f61",
        },
    },
    PalettePreset {
        key: "charcoal_sage",
        label: "Grafite & Sálvia",
        colors: ThemeColorsJson {
            primary: "#222629",
            primary_deep: "#16191b",
            accent: "#6d9178",
            accent_on_primary: "#8aad97",
            surface: "#f0f2ef",
            text: "#2e3330",
            text_strong: "#141715",
            field: "#1c211e",
            muted: "#5c635f",
        },
    },
];

pub const FONT_PAIR_PRESETS: &[FontPairPreset] = &[
    FontPairPreset {
        key: "dm_serif_dm_sans",
        label: "DM Serif Display & DM Sans (Padrão)",
        display: "'DM Serif Display', ui-serif, Georgia, serif",
        body: "'DM Sans', ui-sans-serif, system-ui, sans-serif",
    },
    FontPairPreset {
        key: "instrument",
        label: "Instrument Serif & Instrument Sans",
        display: "'Instrument Serif', ui-serif, Georgia, serif",
        body: "'Instrument Sans', ui-sans-serif, system-ui, sans-serif",
    },
    FontPairPreset {
        key: "playfair_source_sans",
        label: "Playfair Display & Source Sans 3",
        display: "'Playfair Display', ui-serif, Georgia, serif",
        body: "'Source Sans 3', ui-sans-serif, system-ui, sans-serif",
    },
    FontPairPreset {
        key: "cormorant_inter",
        label: "Cormorant Garamond & Inter",
        display: "'Cormorant Garamond', ui-serif, Georgia, serif",
        body: "'Inter', ui-sans-serif, system-ui, sans-serif",
    },
];

impl ResolvedSiteTheme {
    pub fn default_theme() -> Self {
        let preset = &PALETTE_PRESETS[0];
        let font = &FONT_PAIR_PRESETS[0];
        Self {
            palette_key: preset.key.to_owned(),
            colors: ThemeColors {
                primary: preset.colors.primary.to_owned(),
                primary_deep: preset.colors.primary_deep.to_owned(),
                accent: preset.colors.accent.to_owned(),
                accent_on_primary: preset.colors.accent_on_primary.to_owned(),
                surface: preset.colors.surface.to_owned(),
                text: preset.colors.text.to_owned(),
                text_strong: preset.colors.text_strong.to_owned(),
                field: preset.colors.field.to_owned(),
                muted: preset.colors.muted.to_owned(),
            },
            font_pair_key: font.key.to_owned(),
            font_display: font.display.to_owned(),
            font_body: font.body.to_owned(),
            logo_url: None,
            logo_width: None,
            logo_height: None,
            favicon_url: None,
            revision: 0,
            updated_on: None,
        }
    }

    pub fn from_model(theme: &FirmSiteTheme, public_routes: bool, firm_id: i64) -> Self {
        let font = find_font_pair(&theme.font_pair_key).unwrap_or(&FONT_PAIR_PRESETS[0]);
        let colors = if let (
            Some(primary),
            Some(primary_deep),
            Some(accent),
            Some(accent_on_primary),
            Some(surface),
            Some(text),
            Some(text_strong),
            Some(field),
            Some(muted),
        ) = (
            normalize_hex(&theme.primary_color),
            normalize_hex(&theme.primary_deep_color),
            normalize_hex(&theme.accent_color),
            normalize_hex(&theme.accent_on_primary_color),
            normalize_hex(&theme.surface_color),
            normalize_hex(&theme.text_color),
            normalize_hex(&theme.text_strong_color),
            normalize_hex(&theme.field_color),
            normalize_hex(&theme.muted_color),
        ) {
            ThemeColors {
                primary,
                primary_deep,
                accent,
                accent_on_primary,
                surface,
                text,
                text_strong,
                field,
                muted,
            }
        } else {
            return Self::default_theme();
        };

        let palette_key = if theme.palette_key == CUSTOM_PALETTE_KEY || find_palette(&theme.palette_key).is_some() {
            theme.palette_key.clone()
        } else {
            DEFAULT_PALETTE_KEY.to_owned()
        };

        let logo_url = theme.logo_path.as_ref().map(|_| {
            if public_routes {
                format!("/site-assets/logo?v={}", theme.revision)
            } else {
                format!("/adm/site-identity/{firm_id}/theme/logo?v={}", theme.revision)
            }
        });
        let favicon_url = theme.favicon_path.as_ref().map(|_| {
            if public_routes {
                format!("/site-assets/favicon?v={}", theme.revision)
            } else {
                format!("/adm/site-identity/{firm_id}/theme/favicon?v={}", theme.revision)
            }
        });

        Self {
            palette_key,
            colors,
            font_pair_key: font.key.to_owned(),
            font_display: font.display.to_owned(),
            font_body: font.body.to_owned(),
            logo_url,
            logo_width: theme.logo_width,
            logo_height: theme.logo_height,
            favicon_url,
            revision: theme.revision,
            updated_on: theme.updated_on.clone(),
        }
    }
}

/// Shared helper for public site pages, website assistant, and client portal (#62).
pub async fn resolve_for_firm(firm: Option<&Firm>) -> laravel::Result<ResolvedSiteTheme> {
    let Some(firm) = firm else {
        return Ok(ResolvedSiteTheme::default_theme());
    };
    let row = FirmSiteTheme::query()
        .filter(FirmSiteTheme::firm_id.eq(firm.id))
        .first()
        .await?;
    Ok(match row {
        Some(theme) => ResolvedSiteTheme::from_model(&theme, true, firm.id),
        None => ResolvedSiteTheme::default_theme(),
    })
}

pub fn cache_key(firm_id: i64, revision: i64) -> String {
    format!("firm:{firm_id}:site_theme:v{revision}")
}

pub fn find_palette(key: &str) -> Option<&'static PalettePreset> {
    PALETTE_PRESETS.iter().find(|p| p.key == key)
}

pub fn find_font_pair(key: &str) -> Option<&'static FontPairPreset> {
    FONT_PAIR_PRESETS.iter().find(|f| f.key == key)
}

/// Strictly validates and normalizes `#rrggbb` hex colors. Rejects any non-hex characters or CSS injection.
pub fn normalize_hex(input: &str) -> Option<String> {
    let trimmed = input.trim();
    let hex = trimmed.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("#{}", hex.to_ascii_lowercase()))
}

pub fn parse_hex_rgb(input: &str) -> Option<(u8, u8, u8)> {
    let normalized = normalize_hex(input)?;
    let hex = &normalized[1..];
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((r, g, b))
}

fn srgb_channel(channel: u8) -> f64 {
    let c = f64::from(channel) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn relative_luminance(rgb: (u8, u8, u8)) -> f64 {
    0.2126 * srgb_channel(rgb.0) + 0.7152 * srgb_channel(rgb.1) + 0.0722 * srgb_channel(rgb.2)
}

pub fn contrast_ratio(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (lighter, darker) = if la >= lb { (la, lb) } else { (lb, la) };
    (lighter + 0.05) / (darker + 0.05)
}

fn darken_rgb(rgb: (u8, u8, u8), factor: f64) -> String {
    let r = (f64::from(rgb.0) * factor).round().clamp(0.0, 255.0) as u8;
    let g = (f64::from(rgb.1) * factor).round().clamp(0.0, 255.0) as u8;
    let b = (f64::from(rgb.2) * factor).round().clamp(0.0, 255.0) as u8;
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn lighten_towards_white(rgb: (u8, u8, u8), amount: f64) -> (u8, u8, u8) {
    let mix = |c: u8| -> u8 {
        (f64::from(c) + (255.0 - f64::from(c)) * amount)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    (mix(rgb.0), mix(rgb.1), mix(rgb.2))
}

/// Validates palette + color inputs and enforces WCAG 2.1 AA contrast ratios in Rust.
pub fn validate_theme_colors(
    palette_key: &str,
    primary_input: Option<&str>,
    accent_input: Option<&str>,
    surface_input: Option<&str>,
    text_input: Option<&str>,
) -> laravel::Result<ThemeColors> {
    if palette_key != CUSTOM_PALETTE_KEY {
        let Some(preset) = find_palette(palette_key) else {
            return Err(field_error("palette_key", SITE_THEME_INVALID_PALETTE_PT_BR));
        };
        return Ok(ThemeColors {
            primary: preset.colors.primary.to_owned(),
            primary_deep: preset.colors.primary_deep.to_owned(),
            accent: preset.colors.accent.to_owned(),
            accent_on_primary: preset.colors.accent_on_primary.to_owned(),
            surface: preset.colors.surface.to_owned(),
            text: preset.colors.text.to_owned(),
            text_strong: preset.colors.text_strong.to_owned(),
            field: preset.colors.field.to_owned(),
            muted: preset.colors.muted.to_owned(),
        });
    }

    let primary = primary_input
        .and_then(normalize_hex)
        .ok_or_else(|| field_error("primary_color", SITE_THEME_INVALID_HEX_PT_BR))?;
    let accent = accent_input
        .and_then(normalize_hex)
        .ok_or_else(|| field_error("accent_color", SITE_THEME_INVALID_HEX_PT_BR))?;
    let surface = surface_input
        .and_then(normalize_hex)
        .ok_or_else(|| field_error("surface_color", SITE_THEME_INVALID_HEX_PT_BR))?;
    let text = text_input
        .and_then(normalize_hex)
        .ok_or_else(|| field_error("text_color", SITE_THEME_INVALID_HEX_PT_BR))?;

    let primary_rgb = parse_hex_rgb(&primary).expect("validated hex");
    let accent_rgb = parse_hex_rgb(&accent).expect("validated hex");
    let surface_rgb = parse_hex_rgb(&surface).expect("validated hex");
    let text_rgb = parse_hex_rgb(&text).expect("validated hex");
    let white = (255, 255, 255);

    if contrast_ratio(text_rgb, surface_rgb) < 4.5 {
        return Err(field_error("text_color", SITE_THEME_CONTRAST_TEXT_SURFACE_PT_BR));
    }
    if contrast_ratio(white, primary_rgb) < 4.5 {
        return Err(field_error("primary_color", SITE_THEME_CONTRAST_TEXT_PRIMARY_PT_BR));
    }
    if contrast_ratio(accent_rgb, surface_rgb) < 3.0 {
        return Err(field_error("accent_color", SITE_THEME_CONTRAST_ACCENT_SURFACE_PT_BR));
    }

    let primary_deep = darken_rgb(primary_rgb, 0.78);
    let field = darken_rgb(primary_rgb, 0.85);
    let text_strong = darken_rgb(text_rgb, 0.5);
    let text_strong_rgb = parse_hex_rgb(&text_strong).expect("derived hex");
    if contrast_ratio(text_strong_rgb, accent_rgb) < 4.5 {
        return Err(field_error("accent_color", SITE_THEME_CONTRAST_TEXT_ACCENT_PT_BR));
    }
    let muted = {
        let mut candidate = lighten_towards_white(text_rgb, 0.35);
        if contrast_ratio(candidate, surface_rgb) < 4.5 {
            candidate = text_rgb;
        }
        format!("#{:02x}{:02x}{:02x}", candidate.0, candidate.1, candidate.2)
    };
    let accent_on_primary = {
        let mut chosen = accent_rgb;
        if contrast_ratio(chosen, primary_rgb) < 4.5 {
            for step in 1..=10 {
                let candidate = lighten_towards_white(accent_rgb, f64::from(step) * 0.1);
                if contrast_ratio(candidate, primary_rgb) >= 4.5 {
                    chosen = candidate;
                    break;
                }
            }
        }
        format!("#{:02x}{:02x}{:02x}", chosen.0, chosen.1, chosen.2)
    };

    Ok(ThemeColors {
        primary,
        primary_deep,
        accent,
        accent_on_primary,
        surface,
        text,
        text_strong,
        field,
        muted,
    })
}

pub struct SanitizedImage {
    pub bytes: Vec<u8>,
    pub mime_type: &'static str,
    pub width: i32,
    pub height: i32,
}

/// Sniffs raster image format from magic bytes. Explicitly rejects SVG and non-raster formats.
pub fn sniff_raster_image_format(bytes: &[u8]) -> Option<ImageFormat> {
    let trimmed = bytes
        .iter()
        .copied()
        .skip_while(|b| b.is_ascii_whitespace())
        .take(16)
        .collect::<Vec<u8>>();
    if trimmed.starts_with(b"<") {
        return None;
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(ImageFormat::Jpeg)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(ImageFormat::WebP)
    } else {
        None
    }
}

/// Validates, decodes, dimension-checks, and re-encodes an uploaded logo or favicon to PNG,
/// stripping all EXIF/GPS/XMP/text metadata.
pub fn sanitize_image_upload(bytes: &[u8], kind: AssetKind) -> laravel::Result<SanitizedImage> {
    let field = kind.field_name();
    if bytes.is_empty() {
        return Err(field_error(field, SITE_THEME_IMAGE_EMPTY_PT_BR));
    }
    if bytes.len() > kind.max_bytes() {
        return Err(field_error(field, SITE_THEME_IMAGE_TOO_LARGE_PT_BR));
    }
    let Some(format) = sniff_raster_image_format(bytes) else {
        return Err(field_error(field, SITE_THEME_IMAGE_FORMAT_PT_BR));
    };
    let max_dim = kind.max_dim();
    let (width, height) = ImageReader::with_format(Cursor::new(bytes), format)
        .into_dimensions()
        .map_err(|_| field_error(field, SITE_THEME_IMAGE_CORRUPT_PT_BR))?;
    if width < MIN_IMAGE_DIM || height < MIN_IMAGE_DIM || width > max_dim || height > max_dim {
        return Err(field_error(field, SITE_THEME_IMAGE_DIMENSIONS_PT_BR));
    }

    let mut limits = Limits::default();
    limits.max_image_width = Some(max_dim);
    limits.max_image_height = Some(max_dim);
    limits.max_alloc = Some(32 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let img = reader
        .decode()
        .map_err(|_| field_error(field, SITE_THEME_IMAGE_CORRUPT_PT_BR))?;
    let (decoded_w, decoded_h) = img.dimensions();
    if decoded_w != width || decoded_h != height {
        return Err(field_error(field, SITE_THEME_IMAGE_CORRUPT_PT_BR));
    }

    let mut clean_png = Vec::new();
    img.write_to(&mut Cursor::new(&mut clean_png), ImageFormat::Png)
        .map_err(|_| field_error(field, SITE_THEME_IMAGE_CORRUPT_PT_BR))?;

    Ok(SanitizedImage {
        bytes: clean_png,
        mime_type: "image/png",
        width: width as i32,
        height: height as i32,
    })
}

pub async fn store_public_asset(firm_id: i64, kind: AssetKind, bytes: Vec<u8>) -> laravel::Result<String> {
    let prefix = match kind {
        AssetKind::Logo => "logo",
        AssetKind::Favicon => "favicon",
    };
    let path = format!("firms/{firm_id}/{prefix}-{}.png", Uuid::new_v4());
    storage::disk(PUBLIC_SITE_ASSETS_DISK)?.put(&path, bytes).await?;
    Ok(path)
}

pub async fn delete_public_asset(path: Option<&str>) {
    if let Some(path) = path
        && let Ok(disk) = storage::disk(PUBLIC_SITE_ASSETS_DISK)
    {
        let _ = disk.delete(path).await;
    }
}

pub async fn load_or_default_for_update(tx: &mut AnyTransaction<'_>, firm_id: i64) -> laravel::Result<FirmSiteTheme> {
    if let Some(existing) = tx
        .query("SELECT * FROM firm_site_themes WHERE firm_id = $1 FOR UPDATE")
        .bind(firm_id)
        .select_one_as::<FirmSiteTheme>()
        .await?
    {
        return Ok(existing);
    }

    let defaults = ResolvedSiteTheme::default_theme();
    tx.query(
        "INSERT INTO firm_site_themes (
            firm_id, palette_key, primary_color, primary_deep_color, accent_color,
            accent_on_primary_color, surface_color, text_color, text_strong_color,
            field_color, muted_color, font_pair_key, revision
        ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, 0)
        RETURNING *",
    )
    .bind(firm_id)
    .bind(&defaults.palette_key)
    .bind(&defaults.colors.primary)
    .bind(&defaults.colors.primary_deep)
    .bind(&defaults.colors.accent)
    .bind(&defaults.colors.accent_on_primary)
    .bind(&defaults.colors.surface)
    .bind(&defaults.colors.text)
    .bind(&defaults.colors.text_strong)
    .bind(&defaults.colors.field)
    .bind(&defaults.colors.muted)
    .bind(&defaults.font_pair_key)
    .select_one_as::<FirmSiteTheme>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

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

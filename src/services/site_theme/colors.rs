use super::presets::{CUSTOM_PALETTE_KEY, ThemeColors, find_palette};
use crate::services::crm_funnel::field_error;
use crate::support::i18n::*;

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
        return Ok(ThemeColors::from(&preset.colors));
    }

    let primary = required_hex(primary_input, "primary_color")?;
    let accent = required_hex(accent_input, "accent_color")?;
    let surface = required_hex(surface_input, "surface_color")?;
    let text = required_hex(text_input, "text_color")?;

    let [primary_rgb, accent_rgb, surface_rgb, text_rgb] =
        [&primary, &accent, &surface, &text].map(|hex| parse_hex_rgb(hex).expect("validated hex"));
    ensure_base_contrast(primary_rgb, accent_rgb, surface_rgb, text_rgb)?;
    let primary_deep = darken_rgb(primary_rgb, 0.78);
    let field = darken_rgb(primary_rgb, 0.85);
    let text_strong = strong_text(text_rgb, accent_rgb)?;
    let muted = hex_of(muted_rgb(text_rgb, surface_rgb));
    let accent_on_primary = hex_of(accent_on_primary_rgb(accent_rgb, primary_rgb));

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

/// The text color darkened for headings; it must still read on the accent color.
fn strong_text(text_rgb: (u8, u8, u8), accent_rgb: (u8, u8, u8)) -> laravel::Result<String> {
    let text_strong = darken_rgb(text_rgb, 0.5);
    let text_strong_rgb = parse_hex_rgb(&text_strong).expect("derived hex");
    if contrast_ratio(text_strong_rgb, accent_rgb) < 4.5 {
        return Err(field_error("accent_color", SITE_THEME_CONTRAST_TEXT_ACCENT_PT_BR));
    }
    Ok(text_strong)
}

fn ensure_base_contrast(
    primary_rgb: (u8, u8, u8),
    accent_rgb: (u8, u8, u8),
    surface_rgb: (u8, u8, u8),
    text_rgb: (u8, u8, u8),
) -> laravel::Result<()> {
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
    Ok(())
}

fn required_hex(input: Option<&str>, field: &str) -> laravel::Result<String> {
    input
        .and_then(normalize_hex)
        .ok_or_else(|| field_error(field, SITE_THEME_INVALID_HEX_PT_BR))
}

fn hex_of(rgb: (u8, u8, u8)) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb.0, rgb.1, rgb.2)
}

/// The text color lightened for secondary copy, unless that loses AA contrast on the surface.
fn muted_rgb(text_rgb: (u8, u8, u8), surface_rgb: (u8, u8, u8)) -> (u8, u8, u8) {
    let candidate = lighten_towards_white(text_rgb, 0.35);
    if contrast_ratio(candidate, surface_rgb) < 4.5 {
        return text_rgb;
    }
    candidate
}

/// The accent, lightened step by step until it reads on the primary color.
fn accent_on_primary_rgb(accent_rgb: (u8, u8, u8), primary_rgb: (u8, u8, u8)) -> (u8, u8, u8) {
    if contrast_ratio(accent_rgb, primary_rgb) >= 4.5 {
        return accent_rgb;
    }
    (1..=10)
        .map(|step| lighten_towards_white(accent_rgb, f64::from(step) * 0.1))
        .find(|candidate| contrast_ratio(*candidate, primary_rgb) >= 4.5)
        .unwrap_or(accent_rgb)
}

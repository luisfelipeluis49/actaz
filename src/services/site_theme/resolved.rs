use laravel::db::Transaction;
use serde::Serialize;

use super::colors::normalize_hex;
use super::presets::{
    CUSTOM_PALETTE_KEY, DEFAULT_PALETTE_KEY, FONT_PAIR_PRESETS, PALETTE_PRESETS, ThemeColors, find_font_pair,
    find_palette,
};
use crate::models::{Firm, FirmSiteTheme};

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

pub async fn load_or_default_for_update(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<FirmSiteTheme> {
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

use laravel::auth::Authenticated;
use laravel::db;
use laravel::prelude::*;
use laravel::storage;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::config::filesystems::PUBLIC_SITE_ASSETS_DISK;
use crate::http::handlers::law::secure_upload::{self, SecureMultipartRequest};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FirmSiteThemePolicy, User, record_activity};
use crate::services::site_theme::{
    self, AssetKind, DEFAULT_FONT_PAIR_KEY, DEFAULT_PALETTE_KEY, ResolvedSiteTheme, SanitizedImage, ThemeColors,
};
use crate::support::i18n::*;

const SETTINGS_PATH: &str = "/adm/site-identity";

#[laravel::input]
#[serde(deny_unknown_fields)]
struct SiteThemeInput {
    palette_key: String,
    font_pair_key: String,
    primary_color: Option<String>,
    accent_color: Option<String>,
    surface_color: Option<String>,
    text_color: Option<String>,
    theme_revision: Option<i64>,
}

impl laravel::validation::ValidatesRequest for SiteThemeInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }
}

#[laravel::input]
#[serde(deny_unknown_fields)]
struct ResetThemeInput {
    theme_revision: Option<i64>,
}

impl laravel::validation::ValidatesRequest for ResetThemeInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }
}

/// Resolves the caller's firm and requires permission to manage its site theme.
async fn authorize_theme_admin(user: &User, firm_id: i64) -> laravel::Result<()> {
    let firm = FirmContext::resolve_for_user(user).await?.firm;
    if firm.id != firm_id {
        return Err(laravel::abort(404));
    }
    user.authorize(FirmSiteThemePolicy::manage, &firm).await?;
    Ok(())
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    authorize_theme_admin(&user, firm_id).await?;

    let input: SiteThemeInput = request.validate().await?;
    let palette_key = input.palette_key.trim().to_owned();
    let font_pair_key = input.font_pair_key.trim().to_owned();
    if site_theme::find_font_pair(&font_pair_key).is_none() {
        return Err(invalid("font_pair_key", SITE_THEME_INVALID_FONT_PAIR_PT_BR));
    }
    let colors = site_theme::validate_theme_colors(
        &palette_key,
        input.primary_color.as_deref(),
        input.accent_color.as_deref(),
        input.surface_color.as_deref(),
        input.text_color.as_deref(),
    )?;

    Box::pin(db::transaction(async |tx| {
        save_theme(
            tx,
            firm_id,
            user.id,
            input.theme_revision,
            &palette_key,
            &font_pair_key,
            &colors,
        )
        .await
    }))
    .await?;

    Ok(Redirect::to(SETTINGS_PATH).with("status", SITE_THEME_SAVED_PT_BR))
}

async fn write_theme_colors(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    next_revision: i64,
    palette_key: &String,
    font_pair_key: &String,
    colors: &ThemeColors,
) -> laravel::Result<()> {
    let today = crate::services::retention::today()?.to_string();
    tx.query(UPDATE_THEME_COLORS_SQL)
        .bind(firm_id)
        .bind(palette_key)
        .bind(&colors.primary)
        .bind(&colors.primary_deep)
        .bind(&colors.accent)
        .bind(&colors.accent_on_primary)
        .bind(&colors.surface)
        .bind(&colors.text)
        .bind(&colors.text_strong)
        .bind(&colors.field)
        .bind(&colors.muted)
        .bind(font_pair_key)
        .bind(next_revision)
        .bind(user_id)
        .bind(&today)
        .update()
        .await?;
    Ok(())
}

const UPDATE_THEME_COLORS_SQL: &str = "UPDATE firm_site_themes SET
                palette_key = $2,
                primary_color = $3,
                primary_deep_color = $4,
                accent_color = $5,
                accent_on_primary_color = $6,
                surface_color = $7,
                text_color = $8,
                text_strong_color = $9,
                field_color = $10,
                muted_color = $11,
                font_pair_key = $12,
                revision = $13,
                updated_by = $14,
                updated_on = $15,
                updated_at = now()
            WHERE firm_id = $1";

/// Writes the submitted palette and font pair as the next revision, after checking the revision is current.
async fn save_theme(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    submitted_revision: Option<i64>,
    palette_key: &String,
    font_pair_key: &String,
    colors: &ThemeColors,
) -> laravel::Result<()> {
    let current = site_theme::load_or_default_for_update(tx, firm_id).await?;
    if submitted_revision != Some(current.revision) {
        return Err(invalid("theme_revision", SITE_THEME_STALE_PT_BR));
    }

    let next_revision = current.revision.saturating_add(1);
    write_theme_colors(tx, firm_id, user_id, next_revision, palette_key, font_pair_key, colors).await?;

    record_theme_activity(
        user_id,
        firm_id,
        "firm.site_theme_updated",
        json!({
            "palette_key": palette_key,
            "font_pair_key": font_pair_key,
            "revision": next_revision,
        }),
    )
    .await
}

pub async fn reset(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    authorize_theme_admin(&user, firm_id).await?;

    let input: ResetThemeInput = request.validate().await?;
    let defaults = ResolvedSiteTheme::default_theme();

    let old_assets: (Option<String>, Option<String>) = Box::pin(db::transaction(async |tx| {
        reset_theme(tx, firm_id, user.id, input.theme_revision, &defaults).await
    }))
    .await?;

    site_theme::delete_public_asset(old_assets.0.as_deref()).await;
    site_theme::delete_public_asset(old_assets.1.as_deref()).await;

    Ok(Redirect::to(SETTINGS_PATH).with("status", SITE_THEME_RESET_PT_BR))
}

async fn write_default_theme(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    next_revision: i64,
    defaults: &ResolvedSiteTheme,
) -> laravel::Result<()> {
    let today = crate::services::retention::today()?.to_string();
    tx.query(RESET_THEME_SQL)
        .bind(firm_id)
        .bind(DEFAULT_PALETTE_KEY)
        .bind(&defaults.colors.primary)
        .bind(&defaults.colors.primary_deep)
        .bind(&defaults.colors.accent)
        .bind(&defaults.colors.accent_on_primary)
        .bind(&defaults.colors.surface)
        .bind(&defaults.colors.text)
        .bind(&defaults.colors.text_strong)
        .bind(&defaults.colors.field)
        .bind(&defaults.colors.muted)
        .bind(DEFAULT_FONT_PAIR_KEY)
        .bind(next_revision)
        .bind(user_id)
        .bind(&today)
        .update()
        .await?;
    Ok(())
}

const RESET_THEME_SQL: &str = "UPDATE firm_site_themes SET
                palette_key = $2,
                primary_color = $3,
                primary_deep_color = $4,
                accent_color = $5,
                accent_on_primary_color = $6,
                surface_color = $7,
                text_color = $8,
                text_strong_color = $9,
                field_color = $10,
                muted_color = $11,
                font_pair_key = $12,
                logo_path = NULL,
                logo_mime_type = NULL,
                logo_width = NULL,
                logo_height = NULL,
                favicon_path = NULL,
                favicon_mime_type = NULL,
                revision = $13,
                updated_by = $14,
                updated_on = $15,
                updated_at = now()
            WHERE firm_id = $1";

/// Restores the default theme as the next revision and returns the logo and favicon paths it replaced.
async fn reset_theme(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    submitted_revision: Option<i64>,
    defaults: &ResolvedSiteTheme,
) -> laravel::Result<(Option<String>, Option<String>)> {
    let current = site_theme::load_or_default_for_update(tx, firm_id).await?;
    if submitted_revision != Some(current.revision) {
        return Err(invalid("theme_revision", SITE_THEME_STALE_PT_BR));
    }

    let next_revision = current.revision.saturating_add(1);
    write_default_theme(tx, firm_id, user_id, next_revision, defaults).await?;
    record_theme_activity(
        user_id,
        firm_id,
        "firm.site_theme_reset",
        json!({ "revision": next_revision }),
    )
    .await?;
    Ok((current.logo_path, current.favicon_path))
}

pub async fn upload_logo(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
    request: SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    upload_asset(user, firm_id, request, AssetKind::Logo).await
}

pub async fn upload_favicon(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
    request: SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    upload_asset(user, firm_id, request, AssetKind::Favicon).await
}

async fn upload_asset(
    user: User,
    firm_id: i64,
    request: SecureMultipartRequest,
    kind: AssetKind,
) -> laravel::Result<Redirect> {
    authorize_theme_admin(&user, firm_id).await?;

    let upload = secure_upload::parse(request, kind.field_name(), kind.max_bytes()).await?;
    let submitted_revision = upload
        .fields
        .get("theme_revision")
        .and_then(|v| v.trim().parse::<i64>().ok());
    let sanitized = site_theme::sanitize_image_upload(&upload.bytes, kind)?;
    let new_path = site_theme::store_public_asset(firm_id, kind, sanitized.bytes.clone()).await?;

    let tx_result: laravel::Result<Option<String>> = Box::pin(db::transaction(async |tx| {
        save_asset(tx, firm_id, user.id, kind, submitted_revision, &new_path, &sanitized).await
    }))
    .await;

    match tx_result {
        Ok(old_path) => {
            site_theme::delete_public_asset(old_path.as_deref()).await;
            let status = match kind {
                AssetKind::Logo => SITE_THEME_LOGO_SAVED_PT_BR,
                AssetKind::Favicon => SITE_THEME_FAVICON_SAVED_PT_BR,
            };
            Ok(Redirect::to(SETTINGS_PATH).with("status", status))
        }
        Err(err) => {
            site_theme::delete_public_asset(Some(&new_path)).await;
            Err(err)
        }
    }
}

async fn write_logo(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    next_revision: i64,
    today: &String,
    new_path: &String,
    sanitized: &SanitizedImage,
) -> laravel::Result<()> {
    tx.query(UPDATE_LOGO_SQL)
        .bind(firm_id)
        .bind(new_path)
        .bind(sanitized.mime_type)
        .bind(sanitized.width)
        .bind(sanitized.height)
        .bind(next_revision)
        .bind(user_id)
        .bind(today)
        .update()
        .await?;
    Ok(())
}

async fn write_favicon(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    next_revision: i64,
    today: &String,
    new_path: &String,
    sanitized: &SanitizedImage,
) -> laravel::Result<()> {
    tx.query(UPDATE_FAVICON_SQL)
        .bind(firm_id)
        .bind(new_path)
        .bind(sanitized.mime_type)
        .bind(next_revision)
        .bind(user_id)
        .bind(today)
        .update()
        .await?;
    Ok(())
}

const UPDATE_LOGO_SQL: &str = "UPDATE firm_site_themes SET
                        logo_path = $2,
                        logo_mime_type = $3,
                        logo_width = $4,
                        logo_height = $5,
                        revision = $6,
                        updated_by = $7,
                        updated_on = $8,
                        updated_at = now()
                    WHERE firm_id = $1";

const UPDATE_FAVICON_SQL: &str = "UPDATE firm_site_themes SET
                        favicon_path = $2,
                        favicon_mime_type = $3,
                        revision = $4,
                        updated_by = $5,
                        updated_on = $6,
                        updated_at = now()
                    WHERE firm_id = $1";

/// Points the theme at the newly stored asset and returns the path it replaced.
async fn save_asset(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    kind: AssetKind,
    submitted_revision: Option<i64>,
    new_path: &String,
    sanitized: &SanitizedImage,
) -> laravel::Result<Option<String>> {
    let current = site_theme::load_or_default_for_update(tx, firm_id).await?;
    if submitted_revision != Some(current.revision) {
        return Err(invalid("theme_revision", SITE_THEME_STALE_PT_BR));
    }

    let today = crate::services::retention::today()?.to_string();
    let next_revision = current.revision.saturating_add(1);
    let old_path = match kind {
        AssetKind::Logo => {
            write_logo(tx, firm_id, user_id, next_revision, &today, new_path, sanitized).await?;
            current.logo_path
        }
        AssetKind::Favicon => {
            write_favicon(tx, firm_id, user_id, next_revision, &today, new_path, sanitized).await?;
            current.favicon_path
        }
    };

    let action = match kind {
        AssetKind::Logo => "firm.site_theme_logo_updated",
        AssetKind::Favicon => "firm.site_theme_favicon_updated",
    };
    record_theme_activity(user_id, firm_id, action, json!({ "revision": next_revision })).await?;
    Ok(old_path)
}

/// Audit entry for a theme change; the entity is always the firm.
async fn record_theme_activity(
    user_id: i64,
    firm_id: i64,
    action: &str,
    details: serde_json::Value,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(user_id),
        action,
        Some("Firm"),
        Some(firm_id),
        details,
    )
    .await?;
    Ok(())
}

pub async fn show_logo(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
) -> laravel::Result<Response> {
    show_admin_asset(user, firm_id, AssetKind::Logo).await
}

pub async fn show_favicon(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
) -> laravel::Result<Response> {
    show_admin_asset(user, firm_id, AssetKind::Favicon).await
}

async fn show_admin_asset(user: User, firm_id: i64, kind: AssetKind) -> laravel::Result<Response> {
    authorize_theme_admin(&user, firm_id).await?;

    let theme = crate::models::FirmSiteTheme::query()
        .filter(crate::models::FirmSiteTheme::firm_id.eq(firm_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let (path, mime) = match kind {
        AssetKind::Logo => (theme.logo_path, theme.logo_mime_type),
        AssetKind::Favicon => (theme.favicon_path, theme.favicon_mime_type),
    };
    let path = path.ok_or_else(|| laravel::abort(404))?;
    let mime = mime.unwrap_or_else(|| "image/png".to_owned());
    let bytes = storage::disk(PUBLIC_SITE_ASSETS_DISK)?
        .get(&path)
        .await
        .map_err(|_| laravel::abort(404))?;

    Ok(bytes
        .with_header("content-type", &mime)
        .with_header("x-content-type-options", "nosniff")
        .with_header("cache-control", "private, no-store"))
}

fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

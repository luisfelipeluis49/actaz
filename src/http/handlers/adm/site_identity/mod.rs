use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::config::services::Gemini;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::firm::{DEFAULT_WEBSITE_TRANSFER_DESTINATION, PublicSiteIdentity, WebsiteTransferMechanism};
use crate::models::{Firm, FirmPolicy, FirmSiteTheme, User};
use crate::services::agent_routing::{self, FirmMonthlyUsage};
use crate::services::agent_runtime::server_ai_off;
use crate::services::site_theme::{self, ResolvedSiteTheme};

mod ai_limits;
mod erp_ai;
mod microsoft_connector;
mod save;
mod website;
mod website_assistant;

pub use ai_limits::set_ai_limits;
pub use erp_ai::{set_erp_ai, set_erp_ai_auto_run};
pub use microsoft_connector::set_microsoft_connector;
pub use save::save;
pub use website::{save_website, set_website_status};
pub use website_assistant::set_website_assistant;

const SETTINGS_PATH: &str = "/adm/site-identity";

/// The firm of `user`, which must be `firm_id` (else a 404) and which `user` may administer.
async fn manageable_firm(user: &User, firm_id: i64) -> laravel::Result<Firm> {
    let firm = FirmContext::resolve_for_user(user).await?.firm;
    if firm.id != firm_id {
        return Err(laravel::abort(404));
    }
    user.authorize(FirmPolicy::manage_site_identity, &firm).await?;
    Ok(firm)
}

/// Serialises the site identity for the settings page; the AI usage figures are resolved by the caller.
fn identity_props(
    identity: PublicSiteIdentity,
    ai_max_tier: impl serde::Serialize,
    ai_monthly_tokens_used: impl serde::Serialize,
) -> serde_json::Value {
    json!({
        "revision": identity.revision,
        "responsible_name": identity.responsible_name,
        "registrations": identity.registrations,
        "revocation_email": identity.revocation_email,
        "revocation_phone": identity.revocation_phone,
        "website_assistant_enabled": identity.website_assistant_enabled,
        "transfer_basis_confirmed_on": identity.transfer_basis_confirmed_on,
        "transfer_mechanism": identity.transfer_mechanism.map(WebsiteTransferMechanism::key),
        "transfer_destination_countries": identity.transfer_destination_countries.unwrap_or_else(|| DEFAULT_WEBSITE_TRANSFER_DESTINATION.to_owned()),
        "transfer_settings_revision": identity.transfer_settings_revision,
        "erp_ai_enabled": identity.erp_ai_enabled,
        "erp_ai_confirmed_on": identity.erp_ai_confirmed_on,
        "erp_ai_auto_run_read_only": identity.erp_ai_auto_run_read_only,
        "erp_ai_auto_run_confirmed_on": identity.erp_ai_auto_run_confirmed_on,
        "microsoft_connector_enabled": identity.microsoft_connector_enabled,
        "microsoft_connector_confirmed_on": identity.microsoft_connector_confirmed_on,
        "microsoft_connector_revision": identity.microsoft_connector_revision,
        "ai_max_tier": ai_max_tier,
        "ai_monthly_token_budget": identity.ai_monthly_token_budget,
        "ai_classifier_enabled": identity.ai_classifier_enabled,
        "ai_limits_confirmed_on": identity.ai_limits_confirmed_on,
        "ai_monthly_tokens_used": ai_monthly_tokens_used,
    })
}

pub async fn show(Authenticated(user): Authenticated<User>, gemini: Section<Gemini>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmPolicy::manage_site_identity, &ctx.firm).await?;
    let website = website::website_props(&ctx.firm);
    let identity = ctx.firm.public_site_identity.unwrap_or_default();
    let ai_monthly_tokens_used = FirmMonthlyUsage::load(ctx.firm.id).await?.tokens_used;
    let ai_max_tier = agent_routing::tier_label(identity.effective_ai_max_tier());
    let theme = match FirmSiteTheme::query()
        .filter(FirmSiteTheme::firm_id.eq(ctx.firm.id))
        .first()
        .await?
    {
        Some(row) => ResolvedSiteTheme::from_model(&row, false, ctx.firm.id),
        None => ResolvedSiteTheme::default_theme(),
    };
    let props_identity = identity_props(identity, ai_max_tier, ai_monthly_tokens_used);
    Ok(inertia::render(
        "Erp/Adm/SiteIdentity",
        props! {
            firm_name => ctx.firm.name,
            firm_id => ctx.firm.id,
            identity => props_identity,
            ai_server_off => server_ai_off(&gemini),
            website,
            theme => theme,
            theme_presets => site_theme::PALETTE_PRESETS,
            font_pair_presets => site_theme::FONT_PAIR_PRESETS,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

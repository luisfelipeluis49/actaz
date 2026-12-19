use laravel::auth::Authenticated;
use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::{Rule, Rules, ValidatesRequest};
use serde_json::json;

use crate::models::firm::PublicSiteIdentity;
use crate::models::{User, record_activity};
use crate::services::crm_funnel;
use crate::support::i18n::*;

use super::{SETTINGS_PATH, invalid, manageable_firm};

#[laravel::input]
#[serde(deny_unknown_fields)]
struct WebsiteAssistantInput {
    action: String,
    transfer_settings_revision: Option<u64>,
}

impl ValidatesRequest for WebsiteAssistantInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules.field(
            "action",
            [Rule::required().message(SITE_IDENTITY_ASSISTANT_ACTION_PT_BR)],
        ))
    }
}

pub async fn set_website_assistant(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let _firm = manageable_firm(&user, firm_id).await?;

    let input: WebsiteAssistantInput = request.validate().await?;
    let enable = match input.action.as_str() {
        "enable" => true,
        "disable" => false,
        _ => return Err(invalid("action", SITE_IDENTITY_ASSISTANT_ACTION_PT_BR)),
    };

    db::transaction(async |tx| {
        crm_funnel::lock_funnel(tx, firm_id).await?;
        let firm = tx
            .query("SELECT * FROM firms WHERE id = $1")
            .bind(firm_id)
            .select_one_as::<crate::models::Firm>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let mut identity = firm.public_site_identity.clone().unwrap_or_default();
        let was_enabled = identity.website_assistant_enabled;

        if enable && !was_enabled {
            enable_website_assistant(&firm, &mut identity, input.transfer_settings_revision, user.id)?;
        } else if !enable && was_enabled {
            identity.website_assistant_enabled = false;
        } else {
            return Ok(());
        }
        persist_assistant_change(&user, firm_id, firm, identity, enable).await
    })
    .await?;

    Ok(Redirect::to(SETTINGS_PATH).with("status", SITE_IDENTITY_SAVED_PT_BR))
}

/// Opting in needs a published identity, a transfer mechanism and destination countries, and a current
/// transfer revision; the opt-in is recorded as confirmed today by the acting user.
fn enable_website_assistant(
    firm: &crate::models::Firm,
    identity: &mut PublicSiteIdentity,
    transfer_settings_revision: Option<u64>,
    user_id: i64,
) -> laravel::Result<()> {
    if firm.published_site_identity().is_none()
        || identity.transfer_mechanism.is_none()
        || identity
            .transfer_destination_countries
            .as_deref()
            .is_none_or(|countries| countries.trim().is_empty())
    {
        return Err(invalid(
            "transfer_destination_countries",
            SITE_IDENTITY_ASSISTANT_TRANSFER_REQUIRED_PT_BR,
        ));
    }
    if transfer_settings_revision != Some(identity.transfer_settings_revision) {
        return Err(invalid(
            "transfer_destination_countries",
            SITE_IDENTITY_ASSISTANT_TRANSFER_STALE_PT_BR,
        ));
    }
    identity.website_assistant_enabled = true;
    identity.transfer_basis_confirmed_on = Some(crate::services::retention::today()?.to_string());
    identity.transfer_basis_confirmed_by = Some(user_id);
    Ok(())
}

async fn persist_assistant_change(
    user: &User,
    firm_id: i64,
    mut firm: crate::models::Firm,
    identity: PublicSiteIdentity,
    enable: bool,
) -> laravel::Result<()> {
    let action = if enable {
        "firm.website_assistant_enabled"
    } else {
        "firm.website_assistant_disabled"
    };
    let kind = if enable {
        "website_assistant_enabled"
    } else {
        "website_assistant_disabled"
    };
    update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;
    record_activity(
        Some(firm_id),
        Some(user.id),
        action,
        Some("Firm"),
        Some(firm_id),
        json!({ "kind": kind }),
    )
    .await?;
    Ok(())
}

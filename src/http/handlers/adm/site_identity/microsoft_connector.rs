use laravel::auth::Authenticated;
use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::{Rule, Rules, ValidatesRequest};
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FirmPolicy, User, record_activity};
use crate::services::crm_funnel;
use crate::support::i18n::*;

use super::{SETTINGS_PATH, invalid};

#[laravel::input]
#[serde(deny_unknown_fields)]
struct MicrosoftConnectorInput {
    action: String,
    microsoft_connector_revision: Option<u64>,
}

impl ValidatesRequest for MicrosoftConnectorInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules.field(
            "action",
            [Rule::required().message(SITE_IDENTITY_MICROSOFT_ACTION_PT_BR)],
        ))
    }
}

pub async fn set_microsoft_connector(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let firm = FirmContext::resolve_for_user(&user).await?.firm;
    if firm.id != firm_id {
        return Err(laravel::abort(404));
    }
    user.authorize(FirmPolicy::manage_site_identity, &firm).await?;

    let input: MicrosoftConnectorInput = request.validate().await?;
    let enable = match input.action.as_str() {
        "enable" => true,
        "disable" => false,
        _ => return Err(invalid("action", SITE_IDENTITY_MICROSOFT_ACTION_PT_BR)),
    };

    db::transaction(async |tx| {
        crm_funnel::lock_funnel(tx, firm_id).await?;
        let mut firm = tx
            .query("SELECT * FROM firms WHERE id = $1")
            .bind(firm_id)
            .select_one_as::<crate::models::Firm>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let mut identity = firm.public_site_identity.clone().unwrap_or_default();
        let was_enabled = identity.microsoft_connector_enabled;

        if input.microsoft_connector_revision != Some(identity.microsoft_connector_revision) {
            return Err(invalid(
                "microsoft_connector_revision",
                SITE_IDENTITY_MICROSOFT_STALE_PT_BR,
            ));
        }

        if enable && !was_enabled {
            identity.microsoft_connector_enabled = true;
            identity.microsoft_connector_confirmed_on = Some(crate::services::retention::today()?.to_string());
            identity.microsoft_connector_confirmed_by = Some(user.id);
            identity.microsoft_connector_revision = identity.microsoft_connector_revision.saturating_add(1);
        } else if !enable && was_enabled {
            identity.microsoft_connector_enabled = false;
            identity.microsoft_connector_revision = identity.microsoft_connector_revision.saturating_add(1);
            tx.query("DELETE FROM connector_connections WHERE firm_id = $1 AND provider = 'microsoft_365'")
                .bind(firm_id)
                .delete()
                .await?;
            tx.query("DELETE FROM connector_oauth_states WHERE firm_id = $1 AND provider = 'microsoft_365'")
                .bind(firm_id)
                .delete()
                .await?;
        } else {
            return Ok(());
        }

        let action = if enable {
            "firm.microsoft_connector_enabled"
        } else {
            "firm.microsoft_connector_disabled"
        };
        let kind = if enable {
            "microsoft_connector_enabled"
        } else {
            "microsoft_connector_disabled"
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
    })
    .await?;

    Ok(Redirect::to(SETTINGS_PATH).with("status", SITE_IDENTITY_SAVED_PT_BR))
}

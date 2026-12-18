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
    let _firm = manageable_firm(&user, firm_id).await?;

    let input: MicrosoftConnectorInput = request.validate().await?;
    let enable = match input.action.as_str() {
        "enable" => true,
        "disable" => false,
        _ => return Err(invalid("action", SITE_IDENTITY_MICROSOFT_ACTION_PT_BR)),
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
        let was_enabled = identity.microsoft_connector_enabled;

        ensure_connector_revision(&identity, input.microsoft_connector_revision)?;

        if enable && !was_enabled {
            enable_microsoft_connector(&mut identity, user.id)?;
        } else if !enable && was_enabled {
            disable_microsoft_connector(tx, firm_id, &mut identity).await?;
        } else {
            return Ok(());
        }
        persist_connector_change(&user, firm_id, firm, identity, enable).await
    })
    .await?;

    Ok(Redirect::to(SETTINGS_PATH).with("status", SITE_IDENTITY_SAVED_PT_BR))
}

/// Confirms the connector as enabled today by the acting user and bumps the connector revision.
fn enable_microsoft_connector(identity: &mut PublicSiteIdentity, user_id: i64) -> laravel::Result<()> {
    identity.microsoft_connector_enabled = true;
    identity.microsoft_connector_confirmed_on = Some(crate::services::retention::today()?.to_string());
    identity.microsoft_connector_confirmed_by = Some(user_id);
    identity.microsoft_connector_revision = identity.microsoft_connector_revision.saturating_add(1);
    Ok(())
}

fn ensure_connector_revision(identity: &PublicSiteIdentity, submitted: Option<u64>) -> laravel::Result<()> {
    if submitted != Some(identity.microsoft_connector_revision) {
        return Err(invalid(
            "microsoft_connector_revision",
            SITE_IDENTITY_MICROSOFT_STALE_PT_BR,
        ));
    }
    Ok(())
}

/// Switching the connector off bumps its revision and removes the stored connections and pending OAuth states.
async fn disable_microsoft_connector(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    identity: &mut PublicSiteIdentity,
) -> laravel::Result<()> {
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
    Ok(())
}

async fn persist_connector_change(
    user: &User,
    firm_id: i64,
    mut firm: crate::models::Firm,
    identity: PublicSiteIdentity,
    enable: bool,
) -> laravel::Result<()> {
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
}

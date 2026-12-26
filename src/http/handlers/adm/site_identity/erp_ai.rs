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
struct ErpAiInput {
    action: String,
    transfer_settings_revision: Option<u64>,
}

impl ValidatesRequest for ErpAiInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules.field("action", [Rule::required().message(SITE_IDENTITY_ERP_AI_ACTION_PT_BR)]))
    }
}

pub async fn set_erp_ai(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let _firm = manageable_firm(&user, firm_id).await?;

    let input: ErpAiInput = request.validate().await?;
    let enable = match input.action.as_str() {
        "enable" => true,
        "disable" => false,
        _ => return Err(invalid("action", SITE_IDENTITY_ERP_AI_ACTION_PT_BR)),
    };

    db::transaction(async |tx| {
        let firm = lock_firm(tx, firm_id).await?;
        let mut identity = firm.public_site_identity.clone().unwrap_or_default();
        let was_enabled = identity.erp_ai_enabled;

        if enable && !was_enabled {
            enable_erp_ai(&mut identity, input.transfer_settings_revision, user.id)?;
        } else if !enable && was_enabled {
            identity.erp_ai_enabled = false;
            identity.erp_ai_auto_run_read_only = false;
            crate::services::rag::purge_firm_in(tx, firm_id).await?;
        } else {
            return Ok(());
        }
        persist_erp_ai_change(&user, firm_id, firm, identity, enable).await
    })
    .await?;

    let status = if enable { ERP_AI_ON_PT_BR } else { ERP_AI_OFF_PT_BR };
    Ok(Redirect::to(SETTINGS_PATH).with("status", status))
}

/// Locks the firm row for the opt-in change; the firm lock is taken first, then the row is read.
async fn lock_firm(tx: &mut db::Transaction<'_>, firm_id: i64) -> laravel::Result<crate::models::Firm> {
    crm_funnel::lock_funnel(tx, firm_id).await?;
    tx.query("SELECT * FROM firms WHERE id = $1")
        .bind(firm_id)
        .select_one_as::<crate::models::Firm>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// Turning the ERP AI on needs transfer destinations and a current transfer revision.
fn enable_erp_ai(
    identity: &mut PublicSiteIdentity,
    transfer_settings_revision: Option<u64>,
    user_id: i64,
) -> laravel::Result<()> {
    if identity.transfer_mechanism.is_none()
        || identity
            .transfer_destination_countries
            .as_deref()
            .is_none_or(|countries| countries.trim().is_empty())
    {
        return Err(invalid(
            "transfer_destination_countries",
            SITE_IDENTITY_ERP_AI_TRANSFER_REQUIRED_PT_BR,
        ));
    }
    if transfer_settings_revision != Some(identity.transfer_settings_revision) {
        return Err(invalid(
            "transfer_destination_countries",
            SITE_IDENTITY_ERP_AI_TRANSFER_STALE_PT_BR,
        ));
    }
    identity.erp_ai_enabled = true;
    identity.erp_ai_confirmed_on = Some(crate::services::retention::today()?.to_string());
    identity.erp_ai_confirmed_by = Some(user_id);
    Ok(())
}

async fn persist_erp_ai_change(
    user: &User,
    firm_id: i64,
    mut firm: crate::models::Firm,
    identity: PublicSiteIdentity,
    enable: bool,
) -> laravel::Result<()> {
    let action = if enable {
        "firm.erp_ai_enabled"
    } else {
        "firm.erp_ai_disabled"
    };
    let kind = if enable { "erp_ai_enabled" } else { "erp_ai_disabled" };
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

#[laravel::input]
#[serde(deny_unknown_fields)]
struct ErpAiAutoRunInput {
    action: String,
    transfer_settings_revision: Option<u64>,
    confirmed: Option<bool>,
}

impl ValidatesRequest for ErpAiAutoRunInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules.field("action", [Rule::required().message(SITE_IDENTITY_ERP_AI_ACTION_PT_BR)]))
    }
}

pub async fn set_erp_ai_auto_run(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let _firm = manageable_firm(&user, firm_id).await?;

    let input: ErpAiAutoRunInput = request.validate().await?;
    let enable = match input.action.as_str() {
        "enable" => true,
        "disable" => false,
        _ => return Err(invalid("action", SITE_IDENTITY_ERP_AI_ACTION_PT_BR)),
    };
    if enable && input.confirmed != Some(true) {
        return Err(invalid(
            "erp_ai_auto_run_read_only",
            "Marque a caixa de confirmação para ativar a execução sem revisão de plano.",
        ));
    }

    db::transaction(async |tx| {
        let firm = lock_firm(tx, firm_id).await?;
        let mut identity = firm.public_site_identity.clone().unwrap_or_default();
        check_auto_run_allowed(&identity, enable, input.transfer_settings_revision)?;
        if identity.erp_ai_auto_run_read_only == enable {
            return Ok(());
        }
        identity.erp_ai_auto_run_read_only = enable;
        if enable {
            identity.erp_ai_auto_run_confirmed_on = Some(crate::services::retention::today()?.to_string());
            identity.erp_ai_auto_run_confirmed_by = Some(user.id);
        }
        identity.transfer_settings_revision = identity.transfer_settings_revision.saturating_add(1);
        persist_auto_run_change(&user, firm_id, firm, identity, enable).await
    })
    .await?;

    Ok(Redirect::to(SETTINGS_PATH).with("status", SITE_SETTING_SAVED_PT_BR))
}

/// Auto-run can only be enabled while the ERP AI is on, and only against the current transfer revision.
fn check_auto_run_allowed(
    identity: &PublicSiteIdentity,
    enable: bool,
    transfer_settings_revision: Option<u64>,
) -> laravel::Result<()> {
    if enable && !identity.erp_ai_enabled {
        return Err(invalid(
            "erp_ai_auto_run_read_only",
            "Ative a IA no ERP antes de configurar a execução automática de planos.",
        ));
    }
    if transfer_settings_revision != Some(identity.transfer_settings_revision) {
        return Err(invalid(
            "erp_ai_auto_run_read_only",
            "As configurações de IA do escritório foram alteradas em outra aba. Recarregue a página.",
        ));
    }
    Ok(())
}

async fn persist_auto_run_change(
    user: &User,
    firm_id: i64,
    mut firm: crate::models::Firm,
    identity: PublicSiteIdentity,
    enable: bool,
) -> laravel::Result<()> {
    let action = if enable {
        "firm.erp_ai_auto_run_enabled"
    } else {
        "firm.erp_ai_auto_run_disabled"
    };
    let kind = if enable {
        "erp_ai_auto_run_enabled"
    } else {
        "erp_ai_auto_run_disabled"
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

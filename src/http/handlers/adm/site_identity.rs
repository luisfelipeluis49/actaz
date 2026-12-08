use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::{InvalidInput, Rule, Rules, Sometimes, ValidatesRequest};
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::contact_consent::ContactConsent;
use crate::models::firm::{
    DEFAULT_WEBSITE_TRANSFER_DESTINATION, PublicOabRegistration, PublicSiteIdentity, WebsiteTransferMechanism,
};
use crate::models::{FirmPolicy, FirmSiteTheme, User, record_activity};
use crate::services::agent_routing::{self, FirmMonthlyUsage};
use crate::services::crm_funnel;
use crate::services::site_theme::{self, ResolvedSiteTheme};
use crate::support::br_phone::normalize_phone;
use crate::support::i18n::*;
use crate::support::oab::{normalize_number, normalize_section};

const SETTINGS_PATH: &str = "/adm/site-identity";

#[laravel::input]
#[serde(deny_unknown_fields)]
struct SiteIdentityInput {
    responsible_name: Option<String>,
    registrations: Option<String>,
    revocation_email: Option<String>,
    revocation_phone: Option<String>,
    transfer_mechanism: Option<String>,
    transfer_destination_countries: Sometimes<Option<String>>,
}

impl ValidatesRequest for SiteIdentityInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules
            .field(
                "responsible_name",
                [Rule::max_length(160).message(SITE_IDENTITY_NAME_LENGTH_PT_BR)],
            )
            .field(
                "registrations",
                [Rule::max_length(300).message(SITE_IDENTITY_OAB_LENGTH_PT_BR)],
            )
            .field(
                "revocation_email",
                [
                    Rule::email().message(SITE_IDENTITY_EMAIL_PT_BR),
                    Rule::regex(r"\A[A-Za-z0-9_+\-]+(?:\.[A-Za-z0-9_+\-]+)*@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)+\z")
                        .expect("the revocation email pattern must compile")
                        .message(SITE_IDENTITY_EMAIL_PT_BR),
                    Rule::max_length(254).message(SITE_IDENTITY_EMAIL_PT_BR),
                ],
            )
            .field(
                "revocation_phone",
                [Rule::max_length(30).message(SITE_IDENTITY_PHONE_PT_BR)],
            )
            .field(
                "transfer_destination_countries",
                [Rule::max_length(300).message(SITE_IDENTITY_TRANSFER_DESTINATION_LENGTH_PT_BR)],
            ))
    }
}

pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmPolicy::manage_site_identity, &ctx.firm).await?;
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
    let props_identity = json!({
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
    });
    Ok(inertia::render(
        "Erp/Adm/SiteIdentity",
        props! {
            firm_name => ctx.firm.name,
            firm_id => ctx.firm.id,
            identity => props_identity,
            theme => theme,
            theme_presets => site_theme::PALETTE_PRESETS,
            font_pair_presets => site_theme::FONT_PAIR_PRESETS,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn save(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let firm = FirmContext::resolve_for_user(&user).await?.firm;
    if firm.id != firm_id {
        return Err(laravel::abort(404));
    }
    user.authorize(FirmPolicy::manage_site_identity, &firm).await?;

    let input: SiteIdentityInput = request.validate().await?;
    let responsible_name = nonblank(input.responsible_name);
    let registrations = parse_registrations(input.registrations.as_deref().unwrap_or_default())?;
    let revocation_email = nonblank(input.revocation_email);
    let revocation_phone = nonblank(input.revocation_phone)
        .map(|number| normalize_phone(&number).ok_or_else(|| invalid("revocation_phone", SITE_IDENTITY_PHONE_PT_BR)))
        .transpose()?;
    let transfer_mechanism = match input.transfer_mechanism.as_deref() {
        Some("anpd_standard_contractual_clauses") => Some(WebsiteTransferMechanism::AnpdStandardContractualClauses),
        Some(value) if !value.trim().is_empty() => {
            return Err(invalid("transfer_mechanism", SITE_IDENTITY_TRANSFER_MECHANISM_PT_BR));
        }
        _ => None,
    };
    let transfer_destination_countries = input.transfer_destination_countries;

    db::transaction(async |tx| {
        crm_funnel::lock_funnel(tx, firm_id).await?;
        let mut firm = tx
            .query("SELECT * FROM firms WHERE id = $1")
            .bind(firm_id)
            .select_one_as::<crate::models::Firm>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let previous_identity = firm.public_site_identity.clone().unwrap_or_default();
        let next_transfer_mechanism = transfer_mechanism.or(previous_identity.transfer_mechanism);
        let next_transfer_destination_countries = match transfer_destination_countries {
            Sometimes::Missing => previous_identity.transfer_destination_countries.clone(),
            Sometimes::Present(value) => nonblank(value),
        };
        let transfer_settings_changed = next_transfer_mechanism != previous_identity.transfer_mechanism
            || next_transfer_destination_countries != previous_identity.transfer_destination_countries;
        if (previous_identity.website_assistant_enabled || previous_identity.erp_ai_enabled)
            && transfer_settings_changed
        {
            return Err(invalid(
                "transfer_destination_countries",
                if previous_identity.erp_ai_enabled {
                    SITE_IDENTITY_ERP_AI_DISABLE_BEFORE_TRANSFER_CHANGE_PT_BR
                } else {
                    SITE_IDENTITY_ASSISTANT_DISABLE_BEFORE_TRANSFER_CHANGE_PT_BR
                },
            ));
        }
        let transfer_settings_revision = if transfer_settings_changed {
            previous_identity.transfer_settings_revision.saturating_add(1)
        } else {
            previous_identity.transfer_settings_revision
        };
        let identity = PublicSiteIdentity {
            responsible_name,
            registrations,
            revocation_email,
            revocation_phone,
            // Assistant opt-in is changed only by the explicit assistant action endpoint.
            website_assistant_enabled: previous_identity.website_assistant_enabled,
            transfer_basis_confirmed_on: previous_identity.transfer_basis_confirmed_on,
            transfer_basis_confirmed_by: previous_identity.transfer_basis_confirmed_by,
            transfer_mechanism: next_transfer_mechanism,
            transfer_destination_countries: next_transfer_destination_countries,
            transfer_settings_revision,
            erp_ai_enabled: previous_identity.erp_ai_enabled,
            erp_ai_confirmed_on: previous_identity.erp_ai_confirmed_on,
            erp_ai_confirmed_by: previous_identity.erp_ai_confirmed_by,
            erp_ai_auto_run_read_only: previous_identity.erp_ai_auto_run_read_only,
            erp_ai_auto_run_confirmed_on: previous_identity.erp_ai_auto_run_confirmed_on,
            erp_ai_auto_run_confirmed_by: previous_identity.erp_ai_auto_run_confirmed_by,
            microsoft_connector_enabled: previous_identity.microsoft_connector_enabled,
            microsoft_connector_confirmed_on: previous_identity.microsoft_connector_confirmed_on,
            microsoft_connector_confirmed_by: previous_identity.microsoft_connector_confirmed_by,
            microsoft_connector_revision: previous_identity.microsoft_connector_revision,
            ai_max_tier: previous_identity.ai_max_tier,
            ai_monthly_token_budget: previous_identity.ai_monthly_token_budget,
            ai_classifier_enabled: previous_identity.ai_classifier_enabled,
            ai_limits_confirmed_on: previous_identity.ai_limits_confirmed_on,
            ai_limits_confirmed_by: previous_identity.ai_limits_confirmed_by,
        };
        let published = identity.missing().is_empty();
        if identity.revocation_email.is_none()
            && identity.revocation_phone.is_none()
            && firm.legacy_revocation_contact().is_none()
            && ContactConsent::query()
                .filter(ContactConsent::firm_id.eq(firm_id))
                .exists()
                .await?
        {
            return Err(invalid("revocation_email", SITE_IDENTITY_REVOCATION_REQUIRED_PT_BR));
        }
        update!(firm {
            public_site_identity: Some(identity)
        })
        .await?;
        record_activity(
            Some(firm_id),
            Some(user.id),
            "firm.site_identity_updated",
            Some("Firm"),
            Some(firm_id),
            json!({ "published": published }),
        )
        .await?;
        Ok(())
    })
    .await?;

    Ok(Redirect::to(SETTINGS_PATH).with("status", SITE_IDENTITY_SAVED_PT_BR))
}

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
    let firm = FirmContext::resolve_for_user(&user).await?.firm;
    if firm.id != firm_id {
        return Err(laravel::abort(404));
    }
    user.authorize(FirmPolicy::manage_site_identity, &firm).await?;

    let input: WebsiteAssistantInput = request.validate().await?;
    let enable = match input.action.as_str() {
        "enable" => true,
        "disable" => false,
        _ => return Err(invalid("action", SITE_IDENTITY_ASSISTANT_ACTION_PT_BR)),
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
        let was_enabled = identity.website_assistant_enabled;

        if enable && !was_enabled {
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
            if input.transfer_settings_revision != Some(identity.transfer_settings_revision) {
                return Err(invalid(
                    "transfer_destination_countries",
                    SITE_IDENTITY_ASSISTANT_TRANSFER_STALE_PT_BR,
                ));
            }
            identity.website_assistant_enabled = true;
            identity.transfer_basis_confirmed_on = Some(crate::services::retention::today()?.to_string());
            identity.transfer_basis_confirmed_by = Some(user.id);
        } else if !enable && was_enabled {
            identity.website_assistant_enabled = false;
        } else {
            return Ok(());
        }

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
    })
    .await?;

    Ok(Redirect::to(SETTINGS_PATH).with("status", SITE_IDENTITY_SAVED_PT_BR))
}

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
    let firm = FirmContext::resolve_for_user(&user).await?.firm;
    if firm.id != firm_id {
        return Err(laravel::abort(404));
    }
    user.authorize(FirmPolicy::manage_site_identity, &firm).await?;

    let input: ErpAiInput = request.validate().await?;
    let enable = match input.action.as_str() {
        "enable" => true,
        "disable" => false,
        _ => return Err(invalid("action", SITE_IDENTITY_ERP_AI_ACTION_PT_BR)),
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
        let was_enabled = identity.erp_ai_enabled;

        if enable && !was_enabled {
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
            if input.transfer_settings_revision != Some(identity.transfer_settings_revision) {
                return Err(invalid(
                    "transfer_destination_countries",
                    SITE_IDENTITY_ERP_AI_TRANSFER_STALE_PT_BR,
                ));
            }
            identity.erp_ai_enabled = true;
            identity.erp_ai_confirmed_on = Some(crate::services::retention::today()?.to_string());
            identity.erp_ai_confirmed_by = Some(user.id);
        } else if !enable && was_enabled {
            identity.erp_ai_enabled = false;
            identity.erp_ai_auto_run_read_only = false;
            crate::services::rag::purge_firm_in(tx, firm_id).await?;
        } else {
            return Ok(());
        }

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
    })
    .await?;

    Ok(Redirect::to(SETTINGS_PATH).with("status", SITE_IDENTITY_SAVED_PT_BR))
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
    let firm = FirmContext::resolve_for_user(&user).await?.firm;
    if firm.id != firm_id {
        return Err(laravel::abort(404));
    }
    user.authorize(FirmPolicy::manage_site_identity, &firm).await?;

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
        crm_funnel::lock_funnel(tx, firm_id).await?;
        let mut firm = tx
            .query("SELECT * FROM firms WHERE id = $1")
            .bind(firm_id)
            .select_one_as::<crate::models::Firm>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let mut identity = firm.public_site_identity.clone().unwrap_or_default();
        if enable && !identity.erp_ai_enabled {
            return Err(invalid(
                "erp_ai_auto_run_read_only",
                "Ative a IA no ERP antes de configurar a execução automática de planos.",
            ));
        }
        if input.transfer_settings_revision != Some(identity.transfer_settings_revision) {
            return Err(invalid(
                "erp_ai_auto_run_read_only",
                "As configurações de IA do escritório foram alteradas em outra aba. Recarregue a página.",
            ));
        }
        if identity.erp_ai_auto_run_read_only == enable {
            return Ok(());
        }
        identity.erp_ai_auto_run_read_only = enable;
        if enable {
            identity.erp_ai_auto_run_confirmed_on = Some(crate::services::retention::today()?.to_string());
            identity.erp_ai_auto_run_confirmed_by = Some(user.id);
        }
        identity.transfer_settings_revision = identity.transfer_settings_revision.saturating_add(1);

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
    })
    .await?;

    Ok(Redirect::to(SETTINGS_PATH).with("status", SITE_IDENTITY_SAVED_PT_BR))
}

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

#[laravel::input]
#[serde(deny_unknown_fields)]
struct AiLimitsInput {
    max_tier: String,
    monthly_token_budget: Option<i64>,
    classifier_enabled: Option<bool>,
    transfer_settings_revision: Option<u64>,
}

impl ValidatesRequest for AiLimitsInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules.field(
            "max_tier",
            [Rule::required().message("Selecione o nível máximo de modelo permitido.")],
        ))
    }
}

const MAX_MONTHLY_TOKEN_BUDGET: i64 = 1_000_000_000_000;

pub async fn set_ai_limits(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let firm = FirmContext::resolve_for_user(&user).await?.firm;
    if firm.id != firm_id {
        return Err(laravel::abort(404));
    }
    user.authorize(FirmPolicy::manage_site_identity, &firm).await?;

    let input: AiLimitsInput = request.validate().await?;
    let max_tier = agent_routing::parse_tier(&input.max_tier)
        .ok_or_else(|| invalid("max_tier", "Nível máximo de modelo inválido."))?;
    let monthly_token_budget = match input.monthly_token_budget {
        None => None,
        Some(value) if value > MAX_MONTHLY_TOKEN_BUDGET => {
            return Err(invalid(
                "monthly_token_budget",
                "O orçamento mensal de tokens não pode exceder 1.000.000.000.000.",
            ));
        }
        Some(value) if value >= 0 => Some(value as u64),
        Some(_) => {
            return Err(invalid(
                "monthly_token_budget",
                "O orçamento mensal de tokens deve ser maior ou igual a zero.",
            ));
        }
    };
    let classifier_enabled = input.classifier_enabled.unwrap_or(false);

    Box::pin(db::transaction(async |tx| {
        crm_funnel::lock_funnel(tx, firm_id).await?;
        let mut firm = tx
            .query("SELECT * FROM firms WHERE id = $1")
            .bind(firm_id)
            .select_one_as::<crate::models::Firm>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let mut identity = firm.public_site_identity.clone().unwrap_or_default();
        if input.transfer_settings_revision != Some(identity.transfer_settings_revision) {
            return Err(invalid(
                "ai_limits",
                "As configurações de IA do escritório foram alteradas em outra aba. Recarregue a página.",
            ));
        }

        identity.ai_max_tier = Some(max_tier);
        identity.ai_monthly_token_budget = monthly_token_budget;
        identity.ai_classifier_enabled = classifier_enabled;
        identity.ai_limits_confirmed_on = Some(crate::services::retention::today()?.to_string());
        identity.ai_limits_confirmed_by = Some(user.id);
        identity.transfer_settings_revision = identity.transfer_settings_revision.saturating_add(1);

        update!(firm {
            public_site_identity: Some(identity)
        })
        .await?;
        record_activity(
            Some(firm_id),
            Some(user.id),
            "firm.ai_limits_updated",
            Some("Firm"),
            Some(firm_id),
            json!({
                "kind": "ai_limits_updated",
                "max_tier": agent_routing::tier_label(max_tier),
                "monthly_token_budget": monthly_token_budget,
                "classifier_enabled": classifier_enabled,
            }),
        )
        .await?;
        Ok(())
    }))
    .await?;

    Ok(Redirect::to(SETTINGS_PATH).with("status", SITE_IDENTITY_SAVED_PT_BR))
}

fn nonblank(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn parse_registrations(text: &str) -> laravel::Result<Vec<PublicOabRegistration>> {
    let mut registrations = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let pair = line.split_once(char::is_whitespace).and_then(|(state, number)| {
            Some(PublicOabRegistration {
                state: normalize_section(state)?,
                number: normalize_number(number)?,
            })
        });
        let Some(pair) = pair else {
            return Err(invalid("registrations", SITE_IDENTITY_OAB_FORMAT_PT_BR));
        };
        if !registrations.contains(&pair) {
            registrations.push(pair);
        }
        if registrations.len() > 10 {
            return Err(invalid("registrations", SITE_IDENTITY_OAB_LIMIT_PT_BR));
        }
    }
    Ok(registrations)
}

fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

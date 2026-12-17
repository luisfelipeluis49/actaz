use laravel::auth::Authenticated;
use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::{Rule, Rules, ValidatesRequest};
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FirmPolicy, User, record_activity};
use crate::services::agent_routing::{self};
use crate::services::crm_funnel;
use crate::support::i18n::*;

use super::{SETTINGS_PATH, invalid};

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

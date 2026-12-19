use laravel::auth::Authenticated;
use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::{Rule, Rules, ValidatesRequest};
use serde_json::json;

use crate::models::firm::PublicSiteIdentity;
use crate::models::{User, record_activity};
use crate::services::agent_routing::{self};
use crate::services::agents::ModelTier;
use crate::services::crm_funnel;
use crate::support::i18n::*;

use super::{SETTINGS_PATH, invalid, manageable_firm};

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
    let _firm = manageable_firm(&user, firm_id).await?;

    let input: AiLimitsInput = request.validate().await?;
    let max_tier = agent_routing::parse_tier(&input.max_tier)
        .ok_or_else(|| invalid("max_tier", "Nível máximo de modelo inválido."))?;
    let monthly_token_budget = parse_monthly_token_budget(input.monthly_token_budget)?;
    let classifier_enabled = input.classifier_enabled.unwrap_or(false);

    Box::pin(db::transaction(async |tx| {
        save_ai_limits(
            tx,
            &user,
            firm_id,
            input.transfer_settings_revision,
            AiLimits {
                max_tier,
                monthly_token_budget,
                classifier_enabled,
            },
        )
        .await
    }))
    .await?;

    Ok(Redirect::to(SETTINGS_PATH).with("status", SITE_IDENTITY_SAVED_PT_BR))
}

/// Validated AI limits, applied to the firm's site identity as one unit.
struct AiLimits {
    max_tier: ModelTier,
    monthly_token_budget: Option<u64>,
    classifier_enabled: bool,
}

/// Absent means no budget; a negative or oversized value is rejected.
fn parse_monthly_token_budget(value: Option<i64>) -> laravel::Result<Option<u64>> {
    match value {
        None => Ok(None),
        Some(value) if value > MAX_MONTHLY_TOKEN_BUDGET => Err(invalid(
            "monthly_token_budget",
            "O orçamento mensal de tokens não pode exceder 1.000.000.000.000.",
        )),
        Some(value) if value >= 0 => Ok(Some(value as u64)),
        Some(_) => Err(invalid(
            "monthly_token_budget",
            "O orçamento mensal de tokens deve ser maior ou igual a zero.",
        )),
    }
}

async fn save_ai_limits(
    tx: &mut db::Transaction<'_>,
    user: &User,
    firm_id: i64,
    transfer_settings_revision: Option<u64>,
    limits: AiLimits,
) -> laravel::Result<()> {
    crm_funnel::lock_funnel(tx, firm_id).await?;
    let mut firm = tx
        .query("SELECT * FROM firms WHERE id = $1")
        .bind(firm_id)
        .select_one_as::<crate::models::Firm>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    if transfer_settings_revision != Some(identity.transfer_settings_revision) {
        return Err(invalid(
            "ai_limits",
            "As configurações de IA do escritório foram alteradas em outra aba. Recarregue a página.",
        ));
    }

    apply_ai_limits(&mut identity, &limits, user.id)?;

    update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;
    record_ai_limits_updated(user, firm_id, &limits).await
}

/// Sets the limits, confirms them today by the acting user and bumps the transfer settings revision.
fn apply_ai_limits(identity: &mut PublicSiteIdentity, limits: &AiLimits, user_id: i64) -> laravel::Result<()> {
    identity.ai_max_tier = Some(limits.max_tier);
    identity.ai_monthly_token_budget = limits.monthly_token_budget;
    identity.ai_classifier_enabled = limits.classifier_enabled;
    identity.ai_limits_confirmed_on = Some(crate::services::retention::today()?.to_string());
    identity.ai_limits_confirmed_by = Some(user_id);
    identity.transfer_settings_revision = identity.transfer_settings_revision.saturating_add(1);
    Ok(())
}

async fn record_ai_limits_updated(user: &User, firm_id: i64, limits: &AiLimits) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(user.id),
        "firm.ai_limits_updated",
        Some("Firm"),
        Some(firm_id),
        json!({
            "kind": "ai_limits_updated",
            "max_tier": agent_routing::tier_label(limits.max_tier),
            "monthly_token_budget": limits.monthly_token_budget,
            "classifier_enabled": limits.classifier_enabled,
        }),
    )
    .await?;
    Ok(())
}

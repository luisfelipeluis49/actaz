use laravel::auth::Authenticated;
use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::{Rule, Rules, Sometimes, ValidatesRequest};
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::contact_consent::ContactConsent;
use crate::models::firm::{PublicOabRegistration, PublicSiteIdentity, WebsiteTransferMechanism};
use crate::models::{FirmPolicy, User, record_activity};
use crate::services::crm_funnel;
use crate::support::br_phone::normalize_phone;
use crate::support::i18n::*;
use crate::support::oab::{normalize_number, normalize_section};

use super::{SETTINGS_PATH, invalid};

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

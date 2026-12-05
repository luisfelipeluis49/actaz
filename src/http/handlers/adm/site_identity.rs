use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::{InvalidInput, Rule, Rules, ValidatesRequest};
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::contact_consent::ContactConsent;
use crate::models::firm::{PublicOabRegistration, PublicSiteIdentity};
use crate::models::{FirmPolicy, User, record_activity};
use crate::services::crm_funnel;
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
    #[serde(default)]
    website_assistant_enabled: bool,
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
            ))
    }
}

pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmPolicy::manage_site_identity, &ctx.firm).await?;
    let identity = ctx.firm.public_site_identity.unwrap_or_default();
    let props_identity = json!({
        "responsible_name": identity.responsible_name,
        "registrations": identity.registrations,
        "revocation_email": identity.revocation_email,
        "revocation_phone": identity.revocation_phone,
        "website_assistant_enabled": identity.website_assistant_enabled,
        "transfer_basis_confirmed_on": identity.transfer_basis_confirmed_on,
    });
    Ok(inertia::render(
        "Erp/Adm/SiteIdentity",
        props! { firm_name => ctx.firm.name, firm_id => ctx.firm.id, identity => props_identity },
    )
    .without_ssr())
}

pub async fn save(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let mut firm = FirmContext::resolve_for_user(&user).await?.firm;
    if firm.id != firm_id {
        return Err(laravel::abort(404));
    }
    user.authorize(FirmPolicy::manage_site_identity, &firm).await?;

    let input: SiteIdentityInput = request.validate().await?;
    let previous_identity = firm.public_site_identity.clone().unwrap_or_default();
    let confirmed_on = input
        .website_assistant_enabled
        .then(|| crate::services::retention::today().map(|date| date.to_string()))
        .transpose()?;
    let assistant_was_enabled = previous_identity.website_assistant_is_enabled();
    let identity = PublicSiteIdentity {
        responsible_name: nonblank(input.responsible_name),
        registrations: parse_registrations(input.registrations.as_deref().unwrap_or_default())?,
        revocation_email: nonblank(input.revocation_email),
        revocation_phone: nonblank(input.revocation_phone)
            .map(|number| {
                normalize_phone(&number).ok_or_else(|| invalid("revocation_phone", SITE_IDENTITY_PHONE_PT_BR))
            })
            .transpose()?,
        website_assistant_enabled: input.website_assistant_enabled,
        transfer_basis_confirmed_on: confirmed_on.or_else(|| previous_identity.transfer_basis_confirmed_on.clone()),
        transfer_basis_confirmed_by: if input.website_assistant_enabled {
            Some(user.id)
        } else {
            previous_identity.transfer_basis_confirmed_by
        },
    };

    let published = identity.missing().is_empty();
    let assistant_is_enabled = identity.website_assistant_is_enabled();
    db::transaction(async |tx| {
        // Contact intake takes this same firm lock before it can record consent.
        crm_funnel::lock_funnel(tx, firm_id).await?;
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
        if assistant_is_enabled {
            record_activity(
                Some(firm_id),
                Some(user.id),
                "firm.website_assistant_transfer_basis_confirmed",
                Some("Firm"),
                Some(firm_id),
                json!({ "kind": "transfer_basis_confirmed" }),
            )
            .await?;
        } else if assistant_was_enabled {
            record_activity(
                Some(firm_id),
                Some(user.id),
                "firm.website_assistant_disabled",
                Some("Firm"),
                Some(firm_id),
                json!({ "kind": "website_assistant_disabled" }),
            )
            .await?;
        }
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

fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

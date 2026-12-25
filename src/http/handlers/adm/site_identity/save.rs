use laravel::auth::Authenticated;
use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::{InvalidInput, Rule, Rules, Sometimes, ValidatesRequest};
use serde_json::json;

use crate::models::contact_consent::ContactConsent;
use crate::models::firm::{PublicOabRegistration, PublicSiteIdentity, WebsiteTransferMechanism};
use crate::models::{Firm, User, record_activity};
use crate::services::crm_funnel;
use crate::support::br_phone::normalize_phone;
use crate::support::i18n::*;
use crate::support::oab::{normalize_number, normalize_section};

use super::{SETTINGS_PATH, invalid, manageable_firm};

#[laravel::input]
#[serde(deny_unknown_fields)]
struct SiteIdentityInput {
    revision: Option<u64>,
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

/// Form fields after normalisation; parsing failures are reported before the transaction starts.
struct SiteIdentityFields {
    revision: Option<u64>,
    responsible_name: Option<String>,
    registrations: Vec<PublicOabRegistration>,
    revocation_email: Option<String>,
    revocation_phone: Option<String>,
    transfer_mechanism: Option<WebsiteTransferMechanism>,
    transfer_destination_countries: Sometimes<Option<String>>,
}

impl SiteIdentityFields {
    fn parse(input: SiteIdentityInput) -> laravel::Result<Self> {
        let responsible_name = nonblank(input.responsible_name);
        let registrations = parse_registrations(input.registrations.as_deref().unwrap_or_default())?;
        let revocation_email = nonblank(input.revocation_email);
        let revocation_phone = nonblank(input.revocation_phone)
            .map(|number| {
                normalize_phone(&number).ok_or_else(|| invalid("revocation_phone", SITE_IDENTITY_PHONE_PT_BR))
            })
            .transpose()?;
        let transfer_mechanism = match input.transfer_mechanism.as_deref() {
            Some("anpd_standard_contractual_clauses") => Some(WebsiteTransferMechanism::AnpdStandardContractualClauses),
            Some(value) if !value.trim().is_empty() => {
                return Err(invalid("transfer_mechanism", SITE_IDENTITY_TRANSFER_MECHANISM_PT_BR));
            }
            _ => None,
        };
        Ok(Self {
            revision: input.revision,
            responsible_name,
            registrations,
            revocation_email,
            revocation_phone,
            transfer_mechanism,
            transfer_destination_countries: input.transfer_destination_countries,
        })
    }
}

pub async fn save(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let _firm = manageable_firm(&user, firm_id).await?;

    let input: SiteIdentityInput = request.validate().await?;
    let fields = SiteIdentityFields::parse(input)?;

    db::transaction(async |tx| save_identity(tx, &user, firm_id, fields).await).await?;

    Ok(Redirect::to(SETTINGS_PATH).with("status", SITE_IDENTITY_SAVED_PT_BR))
}

async fn save_identity(
    tx: &mut db::Transaction<'_>,
    user: &User,
    firm_id: i64,
    fields: SiteIdentityFields,
) -> laravel::Result<()> {
    crm_funnel::lock_funnel(tx, firm_id).await?;
    let firm = tx
        .query("SELECT * FROM firms WHERE id = $1")
        .bind(firm_id)
        .select_one_as::<Firm>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let previous_identity = firm.public_site_identity.clone().unwrap_or_default();
    if fields.revision != Some(previous_identity.revision) {
        return Err(invalid("revision", SITE_IDENTITY_STALE_PT_BR));
    }
    let identity = next_identity(previous_identity, fields)?;
    let published = identity.missing().is_empty();
    ensure_website_keeps_its_identity(&firm, &identity)?;
    ensure_revocation_contact(&firm, &identity).await?;
    persist_identity(user, firm_id, firm, identity, published).await
}

/// Applies the submitted fields over the stored identity. Opt-ins (assistant, ERP AI, Microsoft connector,
/// AI limits) are changed only by their own endpoints, so every field not listed here carries over unchanged.
fn next_identity(
    previous_identity: PublicSiteIdentity,
    fields: SiteIdentityFields,
) -> laravel::Result<PublicSiteIdentity> {
    let next_transfer_mechanism = fields.transfer_mechanism.or(previous_identity.transfer_mechanism);
    let next_transfer_destination_countries = match fields.transfer_destination_countries {
        Sometimes::Missing => previous_identity.transfer_destination_countries.clone(),
        Sometimes::Present(value) => nonblank(value),
    };
    let transfer_settings_changed = next_transfer_mechanism != previous_identity.transfer_mechanism
        || next_transfer_destination_countries != previous_identity.transfer_destination_countries;
    ensure_transfer_change_allowed(&previous_identity, transfer_settings_changed)?;
    let transfer_settings_revision = if transfer_settings_changed {
        previous_identity.transfer_settings_revision.saturating_add(1)
    } else {
        previous_identity.transfer_settings_revision
    };
    Ok(PublicSiteIdentity {
        revision: previous_identity.revision.saturating_add(1),
        responsible_name: fields.responsible_name,
        registrations: fields.registrations,
        revocation_email: fields.revocation_email,
        revocation_phone: fields.revocation_phone,
        transfer_mechanism: next_transfer_mechanism,
        transfer_destination_countries: next_transfer_destination_countries,
        transfer_settings_revision,
        ..previous_identity
    })
}

/// Transfer settings cannot change while the assistant or ERP AI is enabled.
fn ensure_transfer_change_allowed(previous_identity: &PublicSiteIdentity, changed: bool) -> laravel::Result<()> {
    if (previous_identity.website_assistant_enabled || previous_identity.erp_ai_enabled) && changed {
        return Err(invalid(
            "transfer_destination_countries",
            if previous_identity.erp_ai_enabled {
                SITE_IDENTITY_ERP_AI_DISABLE_BEFORE_TRANSFER_CHANGE_PT_BR
            } else {
                SITE_IDENTITY_ASSISTANT_DISABLE_BEFORE_TRANSFER_CHANGE_PT_BR
            },
        ));
    }
    Ok(())
}

/// A website that is on names who is responsible for it (CED arts. 39, 44 and 46). An identity that is incomplete already
/// may be completed step by step.
fn ensure_website_keeps_its_identity(firm: &Firm, identity: &PublicSiteIdentity) -> laravel::Result<()> {
    let missing = identity.missing();
    if !firm.website_enabled || firm.published_site_identity().is_none() || missing.is_empty() {
        return Ok(());
    }
    let mut errors = InvalidInput::new();
    for field in missing {
        let field = if field == "revocation_contact" {
            "revocation_email"
        } else {
            field
        };
        errors.add(field, SITE_IDENTITY_WEBSITE_ON_PT_BR);
    }
    Err(errors.into())
}

/// People who gave a consent keep the channel to withdraw it.
async fn ensure_revocation_contact(firm: &Firm, identity: &PublicSiteIdentity) -> laravel::Result<()> {
    let next = Firm {
        public_site_identity: Some(identity.clone()),
        ..firm.clone()
    };
    if firm.revocation_contact().is_some()
        && next.revocation_contact().is_none()
        && ContactConsent::query()
            .filter(ContactConsent::firm_id.eq(firm.id))
            .exists()
            .await?
    {
        return Err(invalid("revocation_email", SITE_IDENTITY_REVOCATION_REQUIRED_PT_BR));
    }
    Ok(())
}

async fn persist_identity(
    user: &User,
    firm_id: i64,
    mut firm: Firm,
    identity: PublicSiteIdentity,
    published: bool,
) -> laravel::Result<()> {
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

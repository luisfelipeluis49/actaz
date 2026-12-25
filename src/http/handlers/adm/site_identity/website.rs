//! The content of the firm's public website and its switch "Site público" (ADR 0091).

use laravel::auth::Authenticated;
use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::{Rule, Rules, ValidatesRequest};
use serde_json::{Value, json};

use crate::models::{Firm, PublicSiteContent, PublishedLawyer, User, record_activity};
use crate::services::crm_funnel;
use crate::support::br_phone::{display_phone, normalize_phone};
use crate::support::i18n::*;
use crate::support::oab::{normalize_number, normalize_section};
use crate::support::practice_areas::{PRACTICE_AREAS, is_practice_area};

use super::{SETTINGS_PATH, invalid, manageable_firm};

const MAX_LAWYERS: usize = 30;
const MAX_LAWYER_NAME: usize = 160;

/// What the settings page shows about the website. The designed look of the demo firm is not a setting.
pub(super) fn website_props(firm: &Firm) -> Value {
    let content = firm.public_site_content.clone().unwrap_or_else(|| suggested(firm));
    let areas: Vec<_> = PRACTICE_AREAS
        .iter()
        .map(|(slug, title)| json!({ "slug": slug, "title": title }))
        .collect();
    json!({
        "enabled": firm.website_enabled,
        "revision": content.revision,
        "saved": firm.public_site_content.is_some(),
        "phone": content.phone.as_deref().map(display_phone),
        "email": content.email,
        "address": content.address,
        "office_hours": content.office_hours,
        "practice_areas": content.practice_areas,
        "lawyers": content.lawyers,
        "area_options": areas,
    })
}

/// The first content of the form: the phone and address of the firm's record, except notes such as "placeholder". The
/// address may be a home, so neither is public before an administrator saves the form.
fn suggested(firm: &Firm) -> PublicSiteContent {
    let is_real = |address: &&str| {
        let lower = address.to_lowercase();
        let has_number = address.chars().any(|character| matches!(character, '1'..='9'));
        has_number && !lower.contains("placeholder") && !lower.contains("confirmar")
    };
    PublicSiteContent {
        phone: firm.phone.as_deref().and_then(normalize_phone),
        address: firm.address.as_deref().filter(is_real).map(str::to_owned),
        ..PublicSiteContent::default()
    }
}

#[laravel::input]
#[serde(deny_unknown_fields)]
struct WebsiteInput {
    revision: Option<u64>,
    phone: Option<String>,
    email: Option<String>,
    address: Option<String>,
    office_hours: Option<String>,
    #[serde(default)]
    practice_areas: Vec<String>,
    lawyers: Option<String>,
}

impl ValidatesRequest for WebsiteInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules
            .field("phone", [Rule::max_length(30).message(SITE_IDENTITY_PHONE_PT_BR)])
            .field(
                "email",
                [
                    Rule::email().message(SITE_IDENTITY_EMAIL_PT_BR),
                    Rule::max_length(254).message(SITE_IDENTITY_EMAIL_PT_BR),
                ],
            )
            .field("address", [Rule::max_length(200).message(WEBSITE_ADDRESS_PT_BR)])
            .field("office_hours", [Rule::max_length(80).message(WEBSITE_HOURS_PT_BR)])
            .field(
                "lawyers",
                [Rule::max_length(5000).message(WEBSITE_LAWYERS_LENGTH_PT_BR)],
            ))
    }
}

impl WebsiteInput {
    /// Everything except the revision and the demo part, which are not a choice of the administrator.
    fn into_content(self) -> laravel::Result<PublicSiteContent> {
        let phone = one_line(self.phone)
            .map(|phone| normalize_phone(&phone).ok_or_else(|| invalid("phone", SITE_IDENTITY_PHONE_PT_BR)))
            .transpose()?;
        if self.practice_areas.iter().any(|slug| !is_practice_area(slug)) {
            return Err(invalid("practice_areas", WEBSITE_AREAS_PT_BR));
        }
        let chosen = |slug: &&str| self.practice_areas.iter().any(|area| area == slug);
        let practice_areas = PRACTICE_AREAS.iter().map(|(slug, _)| *slug).filter(chosen);
        Ok(PublicSiteContent {
            phone,
            practice_areas: practice_areas.map(str::to_owned).collect(),
            lawyers: parse_lawyers(self.lawyers.as_deref().unwrap_or_default())?,
            email: one_line(self.email),
            address: one_line(self.address),
            office_hours: one_line(self.office_hours),
            revision: 0,
            demo: None,
        })
    }
}

/// Without the spaces and line breaks around and between the words. An empty field is absent.
fn one_line(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|value| !value.is_empty())
}

fn parse_lawyers(text: &str) -> laravel::Result<Vec<PublishedLawyer>> {
    let mut lawyers = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let lawyer = parse_lawyer(line).ok_or_else(|| invalid("lawyers", WEBSITE_LAWYERS_FORMAT_PT_BR))?;
        if lawyers.len() == MAX_LAWYERS || lawyer.name.chars().count() > MAX_LAWYER_NAME {
            return Err(invalid("lawyers", WEBSITE_LAWYERS_LIMIT_PT_BR));
        }
        if !lawyers.contains(&lawyer) {
            lawyers.push(lawyer);
        }
    }
    Ok(lawyers)
}

/// `SP 12345 Nome Completo`, in the order of the registrations above it on the page.
fn parse_lawyer(line: &str) -> Option<PublishedLawyer> {
    let mut words = line.split_whitespace();
    let state = normalize_section(words.next()?)?;
    let number = normalize_number(words.next()?)?;
    let name = words.collect::<Vec<_>>().join(" ");
    let has_name = name.chars().any(char::is_alphabetic);
    has_name.then_some(PublishedLawyer { name, state, number })
}

/// Saves the content only. It neither turns the website on or off nor touches the designed look of the demo firm.
pub async fn save_website(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let _firm = manageable_firm(&user, firm_id).await?;
    let input: WebsiteInput = request.validate().await?;
    let submitted_revision = input.revision;
    let content = input.into_content()?;

    db::transaction(async |tx| {
        let mut firm = locked_firm(tx, firm_id).await?;
        let PublicSiteContent {
            revision,
            demo,
            practice_areas,
            ..
        } = firm.public_site_content.take().unwrap_or_default();
        if submitted_revision != Some(revision) {
            return Err(invalid("revision", WEBSITE_STALE_PT_BR));
        }
        let counts = json!({ "practice_areas": content.practice_areas.len(), "lawyers": content.lawyers.len() });
        update!(firm {
            public_site_content: Some(PublicSiteContent {
                revision: revision.saturating_add(1),
                demo,
                practice_areas: keep_order(practice_areas, content.practice_areas),
                ..content
            })
        })
        .await?;
        audit(&user, firm_id, "firm.website_content_updated", counts).await
    })
    .await?;

    Ok(Redirect::to(SETTINGS_PATH).with("status", WEBSITE_SAVED_PT_BR))
}

/// A save that does not change the choice does not change its order either: the demo firm's pages have their own order.
fn keep_order(saved: Vec<String>, chosen: Vec<String>) -> Vec<String> {
    let is_same = saved.len() == chosen.len() && chosen.iter().all(|area| saved.contains(area));
    if is_same { saved } else { chosen }
}

#[laravel::input]
#[serde(deny_unknown_fields)]
struct WebsiteStatusInput {
    action: String,
}

impl ValidatesRequest for WebsiteStatusInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules.field("action", [Rule::required().message(WEBSITE_ACTION_PT_BR)]))
    }
}

pub async fn set_website_status(
    Authenticated(user): Authenticated<User>,
    Params(firm_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let _firm = manageable_firm(&user, firm_id).await?;
    let input: WebsiteStatusInput = request.validate().await?;
    let enable = match input.action.as_str() {
        "enable" => true,
        "disable" => false,
        _ => return Err(invalid("action", WEBSITE_ACTION_PT_BR)),
    };

    db::transaction(async |tx| {
        let firm = locked_firm(tx, firm_id).await?;
        switch_website(&user, firm, enable).await
    })
    .await?;

    let status = if enable {
        WEBSITE_ENABLED_PT_BR
    } else {
        WEBSITE_DISABLED_PT_BR
    };
    Ok(Redirect::to(SETTINGS_PATH).with("status", status))
}

/// CED arts. 39, 44 and 46: a lawyer's advertising names the responsible lawyer or firm and the OAB registration, so
/// the website cannot go online without them.
async fn switch_website(user: &User, mut firm: Firm, enable: bool) -> laravel::Result<()> {
    if firm.website_enabled == enable {
        return Ok(());
    }
    if enable && firm.published_site_identity().is_none() {
        return Err(invalid("action", WEBSITE_IDENTITY_REQUIRED_PT_BR));
    }
    update!(firm {
        website_enabled: enable
    })
    .await?;
    let action = if enable {
        "firm.website_enabled"
    } else {
        "firm.website_disabled"
    };
    audit(user, firm.id, action, json!({})).await
}

/// The lock of the other settings of this page, so that two forms saved at once do not undo each other.
async fn locked_firm(tx: &mut db::Transaction<'_>, firm_id: i64) -> laravel::Result<Firm> {
    crm_funnel::lock_funnel(tx, firm_id).await?;
    Firm::find_or_fail(firm_id).await
}

async fn audit(user: &User, firm_id: i64, action: &str, metadata: Value) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(user.id),
        action,
        Some("Firm"),
        Some(firm_id),
        metadata,
    )
    .await?;
    Ok(())
}

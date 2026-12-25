use laravel::auth::policy;
use laravel::db;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{FirmUser, Profile, PublicSiteContent, User};
use crate::support::br_phone::normalize_phone;
use crate::support::model_tier::ModelTier;

pub const DEFAULT_WEBSITE_TRANSFER_DESTINATION: &str =
    "Estados Unidos e demais países onde o Google mantém infraestrutura";

/// The firm that the demo seeder creates. It never exists on a server.
pub const DEMO_FIRM_SLUG: &str = "gammaro-goncalves";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, db::Json)]
pub struct FaqItem {
    pub question: String,
    pub answer: String,
}

/// Explicitly published settings, independent of the firm's legacy metadata and member records.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, db::Json)]
#[serde(default)]
pub struct PublicSiteIdentity {
    /// Grows with every save of the identity form, so that an older tab cannot bring removed data back.
    pub revision: u64,
    pub responsible_name: Option<String>,
    pub registrations: Vec<PublicOabRegistration>,
    pub revocation_email: Option<String>,
    pub revocation_phone: Option<String>,
    pub website_assistant_enabled: bool,
    pub transfer_basis_confirmed_on: Option<String>,
    pub transfer_basis_confirmed_by: Option<i64>,
    pub transfer_mechanism: Option<WebsiteTransferMechanism>,
    pub transfer_destination_countries: Option<String>,
    pub transfer_settings_revision: u64,
    pub erp_ai_enabled: bool,
    pub erp_ai_confirmed_on: Option<String>,
    pub erp_ai_confirmed_by: Option<i64>,
    pub erp_ai_auto_run_read_only: bool,
    pub erp_ai_auto_run_confirmed_on: Option<String>,
    pub erp_ai_auto_run_confirmed_by: Option<i64>,
    pub microsoft_connector_enabled: bool,
    pub microsoft_connector_confirmed_on: Option<String>,
    pub microsoft_connector_confirmed_by: Option<i64>,
    pub microsoft_connector_revision: u64,
    pub ai_max_tier: Option<ModelTier>,
    pub ai_monthly_token_budget: Option<u64>,
    pub ai_classifier_enabled: bool,
    pub ai_limits_confirmed_on: Option<String>,
    pub ai_limits_confirmed_by: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicOabRegistration {
    pub number: String,
    pub state: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebsiteTransferMechanism {
    AnpdStandardContractualClauses,
}

impl WebsiteTransferMechanism {
    pub const fn key(self) -> &'static str {
        match self {
            Self::AnpdStandardContractualClauses => "anpd_standard_contractual_clauses",
        }
    }
}

impl PublicSiteIdentity {
    pub fn website_assistant_is_enabled(&self) -> bool {
        self.website_assistant_enabled
            && self
                .transfer_basis_confirmed_on
                .as_deref()
                .is_some_and(|date| !date.trim().is_empty())
            && self.transfer_basis_confirmed_by.is_some_and(|user_id| user_id > 0)
            && self.transfer_mechanism.is_some()
            && self
                .transfer_destination_countries
                .as_deref()
                .is_some_and(|countries| !countries.trim().is_empty())
    }

    pub fn erp_ai_is_enabled(&self) -> bool {
        self.erp_ai_enabled
            && self
                .erp_ai_confirmed_on
                .as_deref()
                .is_some_and(|date| !date.trim().is_empty())
            && self.erp_ai_confirmed_by.is_some_and(|user_id| user_id > 0)
            && self.transfer_mechanism.is_some()
            && self
                .transfer_destination_countries
                .as_deref()
                .is_some_and(|countries| !countries.trim().is_empty())
    }

    pub fn microsoft_connector_is_enabled(&self) -> bool {
        self.microsoft_connector_enabled
            && self
                .microsoft_connector_confirmed_on
                .as_deref()
                .is_some_and(|date| !date.trim().is_empty())
            && self.microsoft_connector_confirmed_by.is_some_and(|user_id| user_id > 0)
    }

    pub fn effective_ai_max_tier(&self) -> ModelTier {
        self.ai_max_tier.unwrap_or(ModelTier::Reasoning)
    }

    pub fn missing(&self) -> Vec<&'static str> {
        let mut missing = Vec::new();
        if self.responsible_name.as_deref().is_none_or(str::is_empty) {
            missing.push("responsible_name");
        }
        if self.registrations.is_empty() {
            missing.push("registrations");
        }
        if self.revocation_email.as_deref().is_none_or(str::is_empty)
            && self.revocation_phone.as_deref().is_none_or(str::is_empty)
        {
            missing.push("revocation_contact");
        }
        missing
    }
}

#[model]
pub struct Firm {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub domain: Option<String>,
    pub oab_registration: Option<String>,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub whatsapp_number: Option<String>,
    #[default]
    pub faq_items: serde_json::Value,
    #[serde(skip)]
    pub public_site_identity: Option<PublicSiteIdentity>,
    #[default]
    #[serde(skip)]
    pub website_enabled: bool,
    #[serde(skip)]
    pub public_site_content: Option<PublicSiteContent>,
    #[default]
    pub crm_auto_distribution_enabled: bool,
    #[default]
    pub court_filing_a1_custody_enabled: bool,
    #[default]
    pub court_filing_a1_opted_in_at: Option<Timestamp>,
    #[default]
    pub court_filing_a1_opted_in_by: Option<i64>,
    #[default]
    pub nfse_cert_custody_enabled: bool,
    #[default]
    pub nfse_cert_opted_in_at: Option<Timestamp>,
    #[default]
    pub nfse_cert_opted_in_by: Option<i64>,
    #[default]
    pub mcp_enabled: bool,
    #[default]
    pub mcp_enabled_at: Option<Timestamp>,
    #[default]
    pub mcp_enabled_by: Option<i64>,
    #[default]
    pub collection_reminders_auto_send: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Where a person withdraws a consent or uses the rights of the LGPD. Only what the firm has published for it: the phone
/// of the firm's record is not public.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RevocationContact {
    pub email: Option<String>,
    pub phone: Option<String>,
    /// The e-mail is the published office e-mail of the demo firm, which its Privacy page always had.
    pub is_institutional: bool,
}

impl Firm {
    pub fn revocation_contact(&self) -> Option<RevocationContact> {
        let identity = self.public_site_identity.clone().unwrap_or_default();
        let phone = identity.revocation_phone.as_deref().and_then(normalize_phone);
        if identity.revocation_email.is_some() || phone.is_some() {
            return Some(RevocationContact {
                email: identity.revocation_email,
                phone,
                is_institutional: false,
            });
        }
        let content = self.public_site_content.as_ref()?;
        let is_demo = content.demo.is_some() && self.slug == DEMO_FIRM_SLUG;
        content
            .email
            .clone()
            .filter(|_| is_demo)
            .map(|email| RevocationContact {
                email: Some(email),
                phone: None,
                is_institutional: true,
            })
    }

    pub fn published_site_identity(&self) -> Option<&PublicSiteIdentity> {
        self.public_site_identity
            .as_ref()
            .filter(|identity| identity.missing().is_empty())
    }
}

pub struct FirmPolicy;

#[policy]
impl FirmPolicy {
    pub fn view(_user: &User, _firm: &Firm) -> bool {
        true
    }

    pub async fn manage_site_identity(user: &User, firm: &Firm) -> bool {
        let Ok(Some(member)) = FirmUser::active_in_firm(user.id, firm.id).await else {
            return false;
        };
        Self::site_identity_administrator(&member).await.unwrap_or(false)
    }
}

impl FirmPolicy {
    pub async fn site_identity_administrator(member: &FirmUser) -> laravel::Result<bool> {
        Ok(member.active
            && Profile::find(member.profile_id)
                .await?
                .is_some_and(|profile| profile.name == "Administrator"))
    }
}

#[factory(Firm)]
pub struct FirmFactory;

impl FirmFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Firm> {
        let slug = format!("firm-{}", fake.unique().number::<u32>(1..=999_999));
        create!(Firm {
            name: fake.company(),
            slug: slug,
            website_enabled: true,
        })
    }
}

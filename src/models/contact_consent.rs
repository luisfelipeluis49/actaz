use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{ContactPolicy, User};
use crate::support::lenient_encrypted::LenientEncrypted;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConsentPurpose {
    ServiceSensitiveData,
    Newsletter,
    WhatsappMessaging,
}

impl ConsentPurpose {
    pub const ALL: [Self; 3] = [Self::ServiceSensitiveData, Self::Newsletter, Self::WhatsappMessaging];

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|purpose| purpose.key() == value)
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::ServiceSensitiveData => "service_sensitive_data",
            Self::Newsletter => "newsletter",
            Self::WhatsappMessaging => "whatsapp_messaging",
        }
    }
}

#[model]
pub struct ContactConsent {
    pub id: i64,
    pub firm_id: i64,
    pub contact_id: i64,
    pub purpose: String,
    pub status: String,
    #[serde(skip)]
    pub authorized_address: Option<String>,
    pub text_version: String,
    pub text_hash: String,
    pub recorded_at: Timestamp,
    pub channel: String,
    #[default]
    #[serde(skip)]
    pub ip_address: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub user_agent: LenientEncrypted<String>,
    pub recorded_by_id: Option<i64>,
    pub revoked_at: Option<Timestamp>,
    pub grant_id: Option<i64>,
    pub disposition: Option<String>,
}

pub fn normalize_email(address: &str) -> Option<String> {
    let address = address.trim();
    (!address.is_empty()).then(|| address.to_lowercase())
}

/// TODO(newsletter): Any newsletter sender must check this grant for the actual recipient address.
pub async fn active_grant_for(
    firm_id: i64,
    contact_id: i64,
    purpose: ConsentPurpose,
    address: &str,
) -> laravel::Result<Option<ContactConsent>> {
    let Some(address) = normalize_email(address) else {
        return Ok(None);
    };
    Ok(ContactConsent::query()
        .filter(
            ContactConsent::firm_id.eq(firm_id)
                & ContactConsent::contact_id.eq(contact_id)
                & ContactConsent::purpose.eq(purpose.key())
                & ContactConsent::authorized_address.eq(address),
        )
        .order_by(ContactConsent::id.desc())
        .first()
        .await?
        .filter(|consent| consent.status == "active"))
}

pub struct ContactConsentPolicy;

#[policy]
impl ContactConsentPolicy {
    pub async fn view(user: &User, consent: &ContactConsent) -> bool {
        ContactPolicy::view_any(user, consent.firm_id).await
    }

    pub async fn revoke(user: &User, consent: &ContactConsent) -> bool {
        ContactPolicy::create(user, consent.firm_id).await
    }
}

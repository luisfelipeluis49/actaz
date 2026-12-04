use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{ContactPolicy, User};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConsentPurpose {
    ServiceSensitiveData,
    Newsletter,
}

impl ConsentPurpose {
    pub const ALL: [Self; 2] = [Self::ServiceSensitiveData, Self::Newsletter];

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|purpose| purpose.key() == value)
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::ServiceSensitiveData => "service_sensitive_data",
            Self::Newsletter => "newsletter",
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
    pub text_version: String,
    pub text_hash: String,
    pub recorded_at: Timestamp,
    pub channel: String,
    #[serde(skip)]
    pub ip_address: Option<Encrypted<String>>,
    #[serde(skip)]
    pub user_agent: Option<Encrypted<String>>,
    pub recorded_by_id: Option<i64>,
    pub revoked_at: Option<Timestamp>,
    pub grant_id: Option<i64>,
    pub disposition: Option<String>,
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

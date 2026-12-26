use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{FinancePolicy, User};
use crate::support::lenient_encrypted::LenientEncrypted;

#[model(table = "payment_provider_connections")]
pub struct PaymentProviderConnection {
    pub id: i64,
    pub public_id: String,
    pub firm_id: i64,
    pub provider: String,
    pub environment: String,
    #[serde(skip)]
    pub credentials_encrypted: LenientEncrypted<String>,
    #[serde(skip)]
    pub webhook_token_encrypted: LenientEncrypted<String>,
    pub settlement_account_id: i64,
    pub provider_account_id: Option<String>,
    pub credential_version: i64,
    pub status: String,
    pub created_by: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "finance_charges")]
pub struct FinanceCharge {
    pub id: i64,
    pub firm_id: i64,
    pub connection_id: i64,
    pub title_id: i64,
    pub external_reference: Option<String>,
    pub contact_id: Option<i64>,
    pub provider: String,
    pub provider_charge_id: Option<String>,
    pub credential_version_snapshot: i64,
    pub kind: String,
    pub amount_cents: i64,
    pub due_on: String,
    pub status: String,
    #[default]
    #[serde(skip)]
    pub payment_payload_encrypted: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub payment_line_encrypted: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub payer_name_encrypted: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub payer_document_encrypted: LenientEncrypted<String>,
    pub generic_description: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "payment_webhook_inbox")]
pub struct PaymentWebhookInbox {
    pub id: i64,
    pub firm_id: i64,
    pub connection_id: i64,
    pub provider: String,
    pub provider_event_id: String,
    #[serde(skip)]
    pub payload_encrypted: LenientEncrypted<String>,
    pub status: String,
    pub attempts: i16,
    pub charge_id: Option<i64>,
    pub processing_lease_until: Option<Timestamp>,
    pub last_error_code: Option<String>,
    pub received_at: Timestamp,
    pub processed_at: Option<Timestamp>,
}

pub struct PaymentProviderConnectionPolicy;

#[policy]
impl PaymentProviderConnectionPolicy {
    pub async fn view(user: &User, connection: &PaymentProviderConnection) -> bool {
        FinancePolicy::manage(user, connection.firm_id).await
    }

    pub async fn manage(user: &User, connection: &PaymentProviderConnection) -> bool {
        FinancePolicy::manage(user, connection.firm_id).await
            && FinancePolicy::administer_accounts(user, connection.firm_id).await
    }
}

pub struct FinanceChargePolicy;

#[policy]
impl FinanceChargePolicy {
    pub async fn view(user: &User, charge: &FinanceCharge) -> bool {
        FinancePolicy::view(user, charge.firm_id).await
    }

    pub async fn manage(user: &User, charge: &FinanceCharge) -> bool {
        FinancePolicy::manage(user, charge.firm_id).await
    }
}

pub struct PaymentWebhookInboxPolicy;

#[policy]
impl PaymentWebhookInboxPolicy {
    pub async fn view(user: &User, inbox: &PaymentWebhookInbox) -> bool {
        FinancePolicy::manage(user, inbox.firm_id).await
            && FinancePolicy::administer_accounts(user, inbox.firm_id).await
    }
}

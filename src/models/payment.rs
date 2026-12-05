use laravel::crypt::Encrypted;
use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "payment_provider_connections")]
pub struct PaymentProviderConnection {
    pub id: i64,
    pub public_id: String,
    pub firm_id: i64,
    pub provider: String,
    pub environment: String,
    #[serde(skip)]
    pub credentials_encrypted: Encrypted<String>,
    #[serde(skip)]
    pub webhook_token_encrypted: Encrypted<String>,
    pub settlement_account_id: Option<i64>,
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
    pub provider: String,
    pub provider_charge_id: String,
    pub kind: String,
    pub amount_cents: i64,
    pub due_on: String,
    pub status: String,
    #[serde(skip)]
    pub payment_payload_encrypted: Option<Encrypted<String>>,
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
    pub payload_encrypted: Encrypted<String>,
    pub status: String,
    pub attempts: i16,
    pub last_error_code: Option<String>,
    pub received_at: Timestamp,
    pub processed_at: Option<Timestamp>,
}

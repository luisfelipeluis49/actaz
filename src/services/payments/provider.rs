use hmac::Hmac;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::future::Future;
use std::pin::Pin;

pub(super) type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
pub(super) type HmacSha256 = Hmac<Sha256>;

#[derive(Clone, Serialize, Deserialize)]
pub struct Credentials {
    pub api_key: String,
    pub environment: String,
}

#[derive(Clone)]
pub struct Payer {
    pub name: String,
    pub document: String,
}

#[derive(Clone)]
pub struct NewCharge {
    pub local_charge_id: i64,
    pub external_reference: String,
    pub title_id: i64,
    pub amount_cents: i64,
    pub due_on: String,
    pub kind: String,
    pub description: String,
    pub multa_bps: i32,
    pub interest_monthly_bps: i32,
    pub payer: Payer,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ProviderCharge {
    pub id: String,
    pub external_reference: Option<String>,
    pub status: String,
    pub currency: String,
    pub amount_cents: i64,
    pub net_cents: Option<i64>,
    pub payment_id: Option<String>,
    pub paid_on: Option<String>,
    pub payment_payload: Option<String>,
    pub payment_line: Option<String>,
}

pub trait PaymentProvider: Send + Sync {
    fn create_charge<'a>(
        &'a self,
        credentials: &'a Credentials,
        charge: &'a NewCharge,
    ) -> BoxFuture<'a, laravel::Result<ProviderCharge>>;
    fn get_charge<'a>(
        &'a self,
        credentials: &'a Credentials,
        charge_id: &'a str,
    ) -> BoxFuture<'a, laravel::Result<ProviderCharge>>;
    fn find_charge_by_reference<'a>(
        &'a self,
        credentials: &'a Credentials,
        external_reference: &'a str,
    ) -> BoxFuture<'a, laravel::Result<Option<ProviderCharge>>>;
    fn payment_instructions<'a>(
        &'a self,
        credentials: &'a Credentials,
        charge_id: &'a str,
        kind: &'a str,
    ) -> BoxFuture<'a, laravel::Result<(Option<String>, Option<String>)>>;
    fn cancel_charge<'a>(
        &'a self,
        credentials: &'a Credentials,
        charge_id: &'a str,
    ) -> BoxFuture<'a, laravel::Result<()>>;
    fn validate<'a>(
        &'a self,
        credentials: &'a Credentials,
        environment: &'a str,
    ) -> BoxFuture<'a, laravel::Result<bool>>;
    fn account_identity<'a>(&'a self, credentials: &'a Credentials) -> BoxFuture<'a, laravel::Result<String>>;
}

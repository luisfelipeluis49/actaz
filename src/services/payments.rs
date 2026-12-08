//! Firm-owned boleto and Pix provider connections, charges, and webhook inbox.
use std::future::Future;
use std::pin::Pin;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use hmac::{Hmac, KeyInit, Mac};
use laravel::crypt::{self, Encrypted};
use laravel::db::{self, AnyTransaction, FromRow};
use laravel::http::client;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Sha256;
use tokio::sync::Notify;

use crate::services::finance;

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
type HmacSha256 = Hmac<Sha256>;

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

#[derive(Clone, Default)]
pub struct FakeProvider {
    pub charges: Arc<Mutex<Vec<ProviderCharge>>>,
    pub requests: Arc<Mutex<Vec<NewCharge>>>,
    pub get_failures_remaining: Arc<Mutex<u8>>,
    pub cancel_failures_remaining: Arc<Mutex<u8>>,
    pub account_identity: Arc<Mutex<String>>,
    pub block_create: Arc<AtomicBool>,
    pub create_started: Arc<Notify>,
    pub release_create: Arc<Notify>,
    pub block_get: Arc<AtomicBool>,
    pub get_started: Arc<Notify>,
    pub release_get: Arc<Notify>,
    pub cancelled_ids: Arc<Mutex<Vec<String>>>,
}

pub fn configured_test_provider() -> &'static FakeProvider {
    static PROVIDER: OnceLock<FakeProvider> = OnceLock::new();
    PROVIDER.get_or_init(FakeProvider::default)
}

impl PaymentProvider for FakeProvider {
    fn create_charge<'a>(
        &'a self,
        _credentials: &'a Credentials,
        charge: &'a NewCharge,
    ) -> BoxFuture<'a, laravel::Result<ProviderCharge>> {
        let charges = Arc::clone(&self.charges);
        let requests = Arc::clone(&self.requests);
        let block_create = Arc::clone(&self.block_create);
        let create_started = Arc::clone(&self.create_started);
        let release_create = Arc::clone(&self.release_create);
        Box::pin(async move {
            let result = {
                let mut guard = charges.lock().expect("payment fake mutex poisoned");
                let existing = requests
                    .lock()
                    .expect("payment fake requests mutex poisoned")
                    .iter()
                    .position(|request| request.local_charge_id == charge.local_charge_id);
                if let Some(index) = existing {
                    return Ok(guard[index].clone());
                }
                let id = format!("fake-{}", guard.len() + 1);
                let result = ProviderCharge {
                    id: id.clone(),
                    external_reference: Some(charge.external_reference.clone()),
                    status: "PENDING".into(),
                    currency: "BRL".into(),
                    amount_cents: charge.amount_cents,
                    net_cents: None,
                    payment_id: Some(id),
                    paid_on: None,
                    payment_payload: None,
                    payment_line: None,
                };
                requests
                    .lock()
                    .expect("payment fake requests mutex poisoned")
                    .push(charge.clone());
                guard.push(result.clone());
                result
            };
            if block_create.load(Ordering::SeqCst) {
                create_started.notify_one();
                release_create.notified().await;
            }
            Ok(result)
        })
    }

    fn find_charge_by_reference<'a>(
        &'a self,
        _credentials: &'a Credentials,
        external_reference: &'a str,
    ) -> BoxFuture<'a, laravel::Result<Option<ProviderCharge>>> {
        let charges = Arc::clone(&self.charges);
        let requests = Arc::clone(&self.requests);
        let external_reference = external_reference.to_owned();
        Box::pin(async move {
            let local_id = external_reference
                .strip_prefix("actaz-finance-charge-")
                .and_then(|value| value.parse::<i64>().ok());
            let Some(local_id) = local_id else { return Ok(None) };
            let Some(index) = requests
                .lock()
                .expect("payment fake requests mutex poisoned")
                .iter()
                .position(|request| request.local_charge_id == local_id)
            else {
                return Ok(None);
            };
            Ok(charges.lock().expect("payment fake mutex poisoned").get(index).cloned())
        })
    }

    fn payment_instructions<'a>(
        &'a self,
        _credentials: &'a Credentials,
        charge_id: &'a str,
        kind: &'a str,
    ) -> BoxFuture<'a, laravel::Result<(Option<String>, Option<String>)>> {
        let failures = Arc::clone(&self.get_failures_remaining);
        let charge_id = charge_id.to_owned();
        let kind = kind.to_owned();
        Box::pin(async move {
            let mut remaining = failures.lock().expect("payment fake failures mutex poisoned");
            if *remaining > 0 {
                *remaining -= 1;
                return Err(laravel::abort(502));
            }
            let payload = if kind == "pix" {
                Some(format!("fake-pix-payload-{charge_id}"))
            } else {
                Some(format!("https://fake.invalid/boleto/{charge_id}"))
            };
            let line = (kind == "boleto").then(|| format!("fake-identification-field-{charge_id}"));
            Ok((payload, line))
        })
    }

    fn get_charge<'a>(
        &'a self,
        _credentials: &'a Credentials,
        charge_id: &'a str,
    ) -> BoxFuture<'a, laravel::Result<ProviderCharge>> {
        let charges = Arc::clone(&self.charges);
        let failures = Arc::clone(&self.get_failures_remaining);
        let block_get = Arc::clone(&self.block_get);
        let get_started = Arc::clone(&self.get_started);
        let release_get = Arc::clone(&self.release_get);
        Box::pin(async move {
            if block_get.load(Ordering::SeqCst) {
                get_started.notify_one();
                release_get.notified().await;
            }
            let mut remaining = failures.lock().expect("payment fake failures mutex poisoned");
            if *remaining > 0 {
                *remaining -= 1;
                return Err(laravel::abort(502));
            }
            drop(remaining);
            charges
                .lock()
                .expect("payment fake mutex poisoned")
                .iter()
                .find(|charge| charge.id == charge_id)
                .cloned()
                .ok_or_else(|| laravel::abort(404))
        })
    }

    fn cancel_charge<'a>(
        &'a self,
        _credentials: &'a Credentials,
        charge_id: &'a str,
    ) -> BoxFuture<'a, laravel::Result<()>> {
        let charges = Arc::clone(&self.charges);
        let failures = Arc::clone(&self.cancel_failures_remaining);
        let cancelled_ids = Arc::clone(&self.cancelled_ids);
        Box::pin(async move {
            let mut remaining = failures.lock().expect("payment fake cancellation mutex poisoned");
            if *remaining > 0 {
                *remaining -= 1;
                return Err(laravel::abort(502));
            }
            drop(remaining);
            if let Some(charge) = charges
                .lock()
                .expect("payment fake mutex poisoned")
                .iter_mut()
                .find(|charge| charge.id == charge_id)
            {
                charge.status = "CANCELED".into();
                cancelled_ids
                    .lock()
                    .expect("payment fake cancellations mutex poisoned")
                    .push(charge_id.to_owned());
                Ok(())
            } else {
                Err(laravel::abort(404))
            }
        })
    }

    fn validate<'a>(
        &'a self,
        _credentials: &'a Credentials,
        _environment: &'a str,
    ) -> BoxFuture<'a, laravel::Result<bool>> {
        Box::pin(async { Ok(true) })
    }

    fn account_identity<'a>(&'a self, _credentials: &'a Credentials) -> BoxFuture<'a, laravel::Result<String>> {
        let identity = Arc::clone(&self.account_identity);
        Box::pin(async move {
            let value = identity.lock().expect("payment fake identity mutex poisoned");
            Ok(if value.is_empty() {
                "fake-account".to_owned()
            } else {
                value.clone()
            })
        })
    }
}

#[derive(Clone, Copy, Default)]
pub struct AsaasProvider;

impl PaymentProvider for AsaasProvider {
    fn create_charge<'a>(
        &'a self,
        credentials: &'a Credentials,
        charge: &'a NewCharge,
    ) -> BoxFuture<'a, laravel::Result<ProviderCharge>> {
        Box::pin(async move {
            let base = base_url(&credentials.environment);
            let customer_response = client::post(format!("{base}/customers"))
                .header("access_token", &credentials.api_key)
                .timeout(15.seconds())
                .json(
                    json!({"name": charge.payer.name, "cpfCnpj": charge.payer.document, "notificationDisabled": true}),
                )
                .await
                .map_err(|_| laravel::abort(502))?;
            if !customer_response.successful() {
                return Err(laravel::abort(502));
            }
            let customer: Value = customer_response.json().map_err(|_| laravel::abort(502))?;
            let Some(customer_id) = customer.get("id").and_then(Value::as_str) else {
                return Err(laravel::abort(502));
            };
            let value = decimal_value(charge.amount_cents)?;
            let payload = asaas_charge_payload(charge, customer_id, value);
            let response = client::post(format!("{base}/payments"))
                .header("access_token", &credentials.api_key)
                .timeout(15.seconds())
                .json(payload)
                .await
                .map_err(|_| laravel::abort(502))?;
            if !response.successful() {
                return Err(laravel::abort(502));
            }
            let created: Value = response.json().map_err(|_| laravel::abort(502))?;
            provider_charge(&created)
        })
    }

    fn get_charge<'a>(
        &'a self,
        credentials: &'a Credentials,
        charge_id: &'a str,
    ) -> BoxFuture<'a, laravel::Result<ProviderCharge>> {
        Box::pin(async move {
            let response = client::get(format!("{}/payments/{charge_id}", base_url(&credentials.environment)))
                .header("access_token", &credentials.api_key)
                .timeout(15.seconds())
                .await
                .map_err(|_| laravel::abort(502))?;
            if !response.successful() {
                return Err(laravel::abort(502));
            }
            let body: Value = response.json().map_err(|_| laravel::abort(502))?;
            provider_charge(&body).map_err(|_| laravel::abort(502))
        })
    }

    fn find_charge_by_reference<'a>(
        &'a self,
        credentials: &'a Credentials,
        external_reference: &'a str,
    ) -> BoxFuture<'a, laravel::Result<Option<ProviderCharge>>> {
        Box::pin(async move {
            let response = client::get(format!("{}/payments", base_url(&credentials.environment)))
                .header("access_token", &credentials.api_key)
                .query(json!({"externalReference": external_reference, "limit": 1}))
                .timeout(15.seconds())
                .await
                .map_err(|_| laravel::abort(502))?;
            if !response.successful() {
                return Err(laravel::abort(502));
            }
            let body: Value = response.json().map_err(|_| laravel::abort(502))?;
            let Some(item) = body
                .get("data")
                .and_then(Value::as_array)
                .and_then(|items| items.first())
            else {
                return Ok(None);
            };
            Ok(Some(provider_charge(item).map_err(|_| laravel::abort(502))?))
        })
    }

    fn payment_instructions<'a>(
        &'a self,
        credentials: &'a Credentials,
        charge_id: &'a str,
        kind: &'a str,
    ) -> BoxFuture<'a, laravel::Result<(Option<String>, Option<String>)>> {
        Box::pin(async move {
            let base = base_url(&credentials.environment);
            if kind == "pix" {
                let response = client::get(format!("{base}/payments/{charge_id}/pixQrCode"))
                    .header("access_token", &credentials.api_key)
                    .timeout(15.seconds())
                    .await
                    .map_err(|_| laravel::abort(502))?;
                if !response.successful() {
                    return Err(laravel::abort(502));
                }
                let body: Value = response.json().map_err(|_| laravel::abort(502))?;
                return Ok((body.get("payload").and_then(Value::as_str).map(str::to_owned), None));
            }
            let payment = client::get(format!("{base}/payments/{charge_id}"))
                .header("access_token", &credentials.api_key)
                .timeout(15.seconds())
                .await
                .map_err(|_| laravel::abort(502))?;
            if !payment.successful() {
                return Err(laravel::abort(502));
            }
            let payment: Value = payment.json().map_err(|_| laravel::abort(502))?;
            let line = client::get(format!("{base}/payments/{charge_id}/identificationField"))
                .header("access_token", &credentials.api_key)
                .timeout(15.seconds())
                .await
                .map_err(|_| laravel::abort(502))?;
            if !line.successful() {
                return Err(laravel::abort(502));
            }
            let line: Value = line.json().map_err(|_| laravel::abort(502))?;
            Ok((
                payment
                    .get("bankSlipUrl")
                    .and_then(Value::as_str)
                    .or_else(|| payment.get("invoiceUrl").and_then(Value::as_str))
                    .map(str::to_owned),
                line.get("identificationField")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            ))
        })
    }

    fn cancel_charge<'a>(
        &'a self,
        credentials: &'a Credentials,
        charge_id: &'a str,
    ) -> BoxFuture<'a, laravel::Result<()>> {
        Box::pin(async move {
            let response = client::delete(format!("{}/payments/{charge_id}", base_url(&credentials.environment)))
                .header("access_token", &credentials.api_key)
                .timeout(15.seconds())
                .await
                .map_err(|_| laravel::abort(502))?;
            if response.successful() {
                Ok(())
            } else {
                Err(laravel::abort(502))
            }
        })
    }

    fn validate<'a>(
        &'a self,
        credentials: &'a Credentials,
        environment: &'a str,
    ) -> BoxFuture<'a, laravel::Result<bool>> {
        Box::pin(async move {
            let response = client::get(format!("{}/myAccount/status/", base_url(environment)))
                .header("access_token", &credentials.api_key)
                .timeout(15.seconds())
                .await
                .map_err(|_| laravel::abort(502))?;
            Ok(response.successful())
        })
    }

    fn account_identity<'a>(&'a self, credentials: &'a Credentials) -> BoxFuture<'a, laravel::Result<String>> {
        Box::pin(async move {
            let response = client::get(format!("{}/wallets/", base_url(&credentials.environment)))
                .header("access_token", &credentials.api_key)
                .timeout(15.seconds())
                .await
                .map_err(|_| laravel::abort(502))?;
            if !response.successful() {
                return Err(laravel::abort(502));
            }
            let body: Value = response.json().map_err(|_| laravel::abort(502))?;
            body.get("walletId")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| laravel::abort(502))
        })
    }
}

pub fn asaas_base_url(environment: &str) -> &'static str {
    if environment == "sandbox" {
        "https://api-sandbox.asaas.com/v3"
    } else {
        "https://api.asaas.com/v3"
    }
}

fn base_url(environment: &str) -> &'static str {
    asaas_base_url(environment)
}

fn asaas_charge_payload(charge: &NewCharge, customer_id: &str, value: Value) -> Value {
    json!({
        "customer": customer_id,
        "billingType": if charge.kind == "boleto" { "BOLETO" } else { "PIX" },
        "value": value,
        "dueDate": charge.due_on,
        "description": charge.description,
        "externalReference": charge.external_reference,
        "fine": {"value": percentage_value(charge.multa_bps), "type": "PERCENTAGE"},
        "interest": {"value": percentage_value(charge.interest_monthly_bps)}
    })
}

fn decimal_value(cents: i64) -> laravel::Result<Value> {
    serde_json::from_str(&format!("{}.{:02}", cents / 100, cents.abs() % 100)).map_err(Into::into)
}

fn percentage_value(basis_points: i32) -> Value {
    // The finance core stores rates in basis points; Asaas expects percentage points.
    serde_json::from_str(&format!("{}.{:02}", basis_points / 100, basis_points % 100))
        .expect("a bounded basis-point value is a JSON decimal")
}

fn provider_charge(value: &Value) -> laravel::Result<ProviderCharge> {
    let id = value
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| laravel::abort(502))?;
    let amount_cents = value.get("value").and_then(value_cents).unwrap_or(0);
    let net_cents = value.get("netValue").and_then(value_cents);
    Ok(ProviderCharge {
        id: id.to_owned(),
        external_reference: value
            .get("externalReference")
            .and_then(Value::as_str)
            .map(str::to_owned),
        status: value
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("PENDING")
            .to_owned(),
        currency: value
            .get("currency")
            .and_then(Value::as_str)
            .unwrap_or("BRL")
            .to_owned(),
        amount_cents,
        net_cents,
        payment_id: value.get("id").and_then(Value::as_str).map(str::to_owned),
        paid_on: value.get("paymentDate").and_then(Value::as_str).map(str::to_owned),
        payment_payload: value.get("bankSlipUrl").and_then(Value::as_str).map(str::to_owned),
        payment_line: None,
    })
}

#[derive(FromRow)]
pub struct Connection {
    pub id: i64,
    pub public_id: String,
    pub firm_id: i64,
    pub provider: String,
    pub environment: String,
    pub credentials_encrypted: Encrypted<String>,
    pub webhook_token_encrypted: Encrypted<String>,
    pub settlement_account_id: Option<i64>,
    pub provider_account_id: Option<String>,
    pub credential_version: i64,
    pub status: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct Charge {
    pub id: i64,
    pub title_id: i64,
    #[serde(skip)]
    pub legal_case_id: Option<i64>,
    pub kind: String,
    pub amount_cents: String,
    pub due_on: String,
    pub status: String,
    pub generic_description: String,
    pub payment_payload: Option<String>,
    pub payment_line: Option<String>,
}

#[derive(Debug, FromRow)]
struct StoredCharge {
    id: i64,
    title_id: i64,
    legal_case_id: Option<i64>,
    kind: String,
    amount_cents: i64,
    due_on: String,
    status: String,
    generic_description: String,
    payment_payload_encrypted: Option<Encrypted<String>>,
    payment_line_encrypted: Option<Encrypted<String>>,
}

pub async fn connection(firm_id: i64) -> laravel::Result<Option<Connection>> {
    db::query!("SELECT id, public_id::text AS public_id, firm_id, provider, environment, credentials_encrypted, webhook_token_encrypted, settlement_account_id, provider_account_id, credential_version, status FROM payment_provider_connections WHERE firm_id={firm_id} AND status='active'")
        .select_one_as::<Connection>().await
}

pub async fn charges(firm_id: i64) -> laravel::Result<Vec<Charge>> {
    let rows = db::query!("SELECT c.id,c.title_id,l.legal_case_id,c.kind,c.amount_cents,c.due_on::text AS due_on,c.status,c.generic_description,c.payment_payload_encrypted,c.payment_line_encrypted FROM finance_charges c LEFT JOIN finance_title_links l ON l.firm_id=c.firm_id AND l.title_id=c.title_id WHERE c.firm_id={firm_id} ORDER BY c.created_at DESC,c.id DESC LIMIT 200")
        .select_as::<StoredCharge>().await?;
    rows.into_iter()
        .map(|row| {
            Ok(Charge {
                id: row.id,
                title_id: row.title_id,
                legal_case_id: row.legal_case_id,
                kind: row.kind,
                amount_cents: row.amount_cents.to_string(),
                due_on: row.due_on,
                status: row.status,
                generic_description: row.generic_description,
                payment_payload: row.payment_payload_encrypted.map(|value| value.as_str().to_owned()),
                payment_line: row.payment_line_encrypted.map(|value| value.as_str().to_owned()),
            })
        })
        .collect()
}

pub async fn create_charge<P: PaymentProvider>(
    firm_id: i64,
    title_id: i64,
    kind: &str,
    amount_cents: Option<i64>,
    due_on: &str,
    provider: &P,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    if !matches!(kind, "boleto" | "pix") {
        return validation_error("kind", "Selecione boleto ou PIX.");
    }
    let (connection, credentials, charge_id, external_reference, provider_charge_id, status, cancellation_error, input) = db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        let connection = tx.query("SELECT id,public_id::text AS public_id,firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,provider_account_id,credential_version,status FROM payment_provider_connections WHERE firm_id=$1 AND status='active' FOR SHARE")
            .bind(firm_id).select_one_as::<Connection>().await?.ok_or_else(|| laravel::abort(404))?;
        let credentials = credentials(&connection)?;
        let title = tx.query("SELECT t.amount_cents,t.status,t.kind,t.due_on::text,t.competence_month::text,l.contact_id,c.name,c.contact_type FROM finance_titles t LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id LEFT JOIN contacts c ON c.firm_id=l.firm_id AND c.id=l.contact_id WHERE t.firm_id=$1 AND t.id=$2 FOR UPDATE OF t")
            .bind(firm_id).bind(title_id).select_one_as::<(i64,String,String,String,String,Option<i64>,Option<String>,Option<String>)>().await?.ok_or_else(|| laravel::abort(404))?;
        if title.2 != "receber" || !matches!(title.1.as_str(), "aberto" | "parcial") {
            return validation_error("title_id", "A cobrança só pode ser criada para um título a receber em aberto ou parcial.");
        }
        if kind == "boleto" && connection.environment == "producao" {
            let released = tx.query("SELECT boleto_liberado FROM firms WHERE id=$1").bind(firm_id).scalar::<bool>().await?.unwrap_or(false);
            if !released { return validation_error("kind", "Boleto em produção bloqueado: registre a confirmação escrita do provedor conforme a regra 15 e o ADR 0034."); }
        }
        let Some(contact_id) = title.5 else { return validation_error("title_id", "Este título precisa estar vinculado a um contato cliente."); };
        let Some(name) = title.6 else { return Err(laravel::abort(404)); };
        if title.7.as_deref() != Some("client") {
            return validation_error("title_id", "Vincule o título a um contato cliente antes de gerar a cobrança.");
        }
        let document = tx.query("SELECT document_kind,document_encrypted FROM finance_contact_documents WHERE firm_id=$1 AND contact_id=$2")
            .bind(firm_id).bind(contact_id).select_one_as::<(String,Encrypted<String>)>().await?;
        let Some((_, document)) = document else { return validation_error("document", "Complete o CPF ou CNPJ do contato antes de gerar a cobrança."); };
        let paid = tx.query("SELECT COALESCE(sum(principal_cents),0)::bigint FROM finance_title_settlements WHERE firm_id=$1 AND title_id=$2 AND reversed_by_entry_id IS NULL")
            .bind(firm_id).bind(title_id).scalar::<i64>().await?.unwrap_or(0);
        let remaining = title.0.checked_sub(paid).filter(|value| *value > 0).ok_or_else(|| laravel::abort(422))?;
        let amount_cents = amount_cents.unwrap_or(remaining);
        if amount_cents <= 0 || amount_cents > remaining { return validation_error("amount_brl", "O valor deve ser positivo e não pode exceder o saldo do título."); }
        let description = format!("Honorários advocatícios — Título nº {title_id} — Ref. {}/{}", &title.4[5..7], &title.4[0..4]);
        let title_snapshot = tx.query("SELECT multa_bps,encargos_mode,contratual_monthly_bps FROM finance_title_charges WHERE firm_id=$1 AND title_id=$2")
            .bind(firm_id).bind(title_id).select_one_as::<(i32,String,Option<i32>)>().await?;
        let (multa_bps, encargos_mode, monthly_bps) = title_snapshot.unwrap_or((0, "legal".to_owned(), None));
        let interest_monthly_bps = if encargos_mode == "contratual" { monthly_bps.unwrap_or(0) } else { 0 };
        let existing = tx.query("SELECT id,external_reference,provider_charge_id,status,kind,amount_cents,due_on::text,payer_name_encrypted,payer_document_encrypted,multa_bps_snapshot,encargos_mode_snapshot,interest_monthly_bps_snapshot,cancellation_error_code FROM finance_charges WHERE firm_id=$1 AND connection_id=$2 AND title_id=$3 AND status IN ('criando','aguardando_dados','pendente','confirmado','cancelamento_pendente','requer_conciliacao','erro') ORDER BY id DESC LIMIT 1 FOR UPDATE")
            .bind(firm_id).bind(connection.id).bind(title_id)
            .select_one_as::<(i64,Option<String>,Option<String>,String,String,i64,String,Option<Encrypted<String>>,Option<Encrypted<String>>,i32,String,i32,Option<String>)>().await?;
        let (charge_id, provider_charge_id, external_reference, saved_status, cancellation_error, payer, multa_bps, interest_monthly_bps) = if let Some((id, saved_reference, provider_id, saved_status, saved_kind, saved_amount, saved_due, saved_name, saved_document, saved_multa_bps, _saved_mode, saved_interest_bps, cancellation_error)) = existing {
            if saved_status == "erro" && provider_id.is_some() {
                return validation_error("title_id", "Esta cobrança exige revisão administrativa antes de uma nova tentativa.");
            }
            if saved_kind != kind || saved_amount != amount_cents || saved_due != due_on {
                return validation_error("title_id", "Já existe uma tentativa de cobrança com outros dados para este título.");
            }
            let external_reference = saved_reference.unwrap_or_else(|| format!("actaz-finance-charge-{id}"));
            let name = saved_name.map(|value| value.as_str().to_owned()).unwrap_or(name);
            let document = saved_document.map(|value| value.as_str().to_owned()).unwrap_or_else(|| document.as_str().to_owned());
            (id, provider_id, external_reference, saved_status, cancellation_error, Payer { name, document }, saved_multa_bps, saved_interest_bps)
        } else {
            let name_encrypted = crypt::encrypt_string(&name)?;
            let document_encrypted = crypt::encrypt_string(document.as_str())?;
            let charge_id = tx.query("INSERT INTO finance_charges(firm_id,connection_id,title_id,provider,kind,amount_cents,due_on,status,payment_payload_encrypted,generic_description,contact_id,payer_name_encrypted,payer_document_encrypted,multa_bps_snapshot,encargos_mode_snapshot,interest_monthly_bps_snapshot,credential_version_snapshot) VALUES($1,$2,$3,$4,$5,$6,$7::date,'criando',NULL,$8,$9,$10,$11,$12,$13,$14,$15) RETURNING id")
                .bind(firm_id).bind(connection.id).bind(title_id).bind(connection.provider.as_str()).bind(kind).bind(amount_cents).bind(due_on).bind(description.as_str()).bind(contact_id).bind(name_encrypted.as_str()).bind(document_encrypted.as_str()).bind(multa_bps).bind(encargos_mode.as_str()).bind(interest_monthly_bps).bind(connection.credential_version)
                .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
            let external_reference = format!("actaz-finance-charge-{charge_id}");
            tx.query("UPDATE finance_charges SET external_reference=$1 WHERE firm_id=$2 AND id=$3")
                .bind(external_reference.as_str()).bind(firm_id).bind(charge_id).update().await?;
            audit(tx, firm_id, audit_user_id, "finance.charge.created", "FinanceCharge", charge_id, json!({"kind": kind})).await?;
            (charge_id, None, external_reference, "criando".to_owned(), None, Payer { name, document: document.as_str().to_owned() }, multa_bps, interest_monthly_bps)
        };
        let saved_name = crypt::encrypt_string(&payer.name)?;
        let saved_document = crypt::encrypt_string(&payer.document)?;
        tx.query("UPDATE finance_charges SET external_reference=COALESCE(external_reference,$1),contact_id=$2,payer_name_encrypted=COALESCE(payer_name_encrypted,$3),payer_document_encrypted=COALESCE(payer_document_encrypted,$4) WHERE firm_id=$5 AND id=$6")
            .bind(external_reference.as_str()).bind(contact_id).bind(saved_name.as_str()).bind(saved_document.as_str()).bind(firm_id).bind(charge_id).update().await?;
        let provider_input = NewCharge {
            local_charge_id: charge_id, external_reference: external_reference.clone(), title_id, amount_cents,
            due_on: due_on.to_owned(), kind: kind.to_owned(), description,
            multa_bps, interest_monthly_bps,
            payer,
        };
        Ok((connection, credentials, charge_id, external_reference, provider_charge_id, saved_status, cancellation_error, provider_input))
    }).await?;

    if matches!(status.as_str(), "cancelamento_pendente" | "requer_conciliacao") && provider_charge_id.is_some() {
        return Ok(charge_id);
    }
    let result = if let Some(provider_charge_id) = provider_charge_id.as_deref() {
        provider.get_charge(&credentials, provider_charge_id).await?
    } else {
        let claimed = db::transaction(async |tx| {
            tx.query("UPDATE finance_charges SET provider_creation_lease_until=now()+interval '10 minutes',credential_version_snapshot=$1,updated_at=now() WHERE firm_id=$2 AND id=$3 AND provider_charge_id IS NULL AND status NOT IN ('recebido','pago_simulado','cancelado','pago_apos_cancelamento','refundado') AND (provider_creation_lease_until IS NULL OR provider_creation_lease_until<=now()) RETURNING id")
                .bind(connection.credential_version).bind(firm_id).bind(charge_id).select_one_as::<(i64,)>().await
        }).await?.is_some();
        if !claimed {
            return Ok(charge_id);
        }
        let found = match provider
            .find_charge_by_reference(&credentials, &external_reference)
            .await
        {
            Ok(found) => found,
            Err(error) => {
                set_charge_failed(firm_id, charge_id, "provider_lookup_error").await?;
                return Err(error);
            }
        };
        match found {
            Some(found) => found,
            None => {
                if !matches!(
                    status.as_str(),
                    "criando" | "aguardando_dados" | "pendente" | "confirmado" | "erro"
                ) || cancellation_error.is_some()
                {
                    db::query!("UPDATE finance_charges SET provider_creation_lease_until=NULL WHERE firm_id={firm_id} AND id={charge_id}")
                        .update().await?;
                    return Ok(charge_id);
                }
                match provider.create_charge(&credentials, &input).await {
                    Ok(created) => created,
                    Err(error) => {
                        set_charge_failed(firm_id, charge_id, "provider_error").await?;
                        return Err(error);
                    }
                }
            }
        }
    };
    if result.id.is_empty()
        || result.amount_cents != input.amount_cents
        || result.currency != "BRL"
        || result
            .external_reference
            .as_deref()
            .is_some_and(|value| value != external_reference)
    {
        set_charge_failed(firm_id, charge_id, "provider_mismatch").await?;
        return validation_error(
            "charge",
            "O provedor retornou dados incompatíveis com a cobrança solicitada.",
        );
    }
    // Save the remote ID before retryable instruction retrieval; the credential version guards in-flight rotations.
    let creation_status = if result.status == "RECEIVED" {
        "confirmado"
    } else {
        map_charge_status(&result.status)
    };
    let instruction_status = "aguardando_dados";
    if provider_charge_id.is_none()
        && !persist_provider_charge_id(
            firm_id,
            connection.id,
            charge_id,
            connection.credential_version,
            &result,
            instruction_status,
            provider,
            &credentials,
        )
        .await?
    {
        return validation_error(
            "api_key",
            "A chave do provedor mudou durante a criação; a cobrança foi cancelada.",
        );
    }
    if provider_charge_id.is_some() {
        db::transaction(async |tx| {
            transition_charge_status_tx(tx, firm_id, charge_id, instruction_status, Some(&result.id), None).await?;
            Ok(())
        })
        .await?;
    }
    let (payment_payload, payment_line) = provider
        .payment_instructions(&credentials, &result.id, &input.kind)
        .await?;
    if (input.kind == "pix" && payment_payload.is_none()) || (input.kind == "boleto" && payment_line.is_none()) {
        return Err(laravel::abort(502));
    }
    let encrypted_payload = payment_payload.as_deref().map(crypt::encrypt_string).transpose()?;
    let encrypted_line = payment_line.as_deref().map(crypt::encrypt_string).transpose()?;
    db::transaction(async |tx| {
        let next_status = transition_charge_status_tx(tx, firm_id, charge_id, creation_status, Some(&result.id), None).await?;
        tx.query("UPDATE finance_charges SET status=$1,payment_payload_encrypted=$2,payment_line_encrypted=$3,updated_at=now() WHERE firm_id=$4 AND id=$5")
            .bind(next_status).bind(encrypted_payload.as_deref()).bind(encrypted_line.as_deref()).bind(firm_id).bind(charge_id).update().await?;
        Ok(())
    }).await?;
    Ok(charge_id)
}

pub async fn cancel_charge<P: PaymentProvider>(
    firm_id: i64,
    charge_id: i64,
    _provider: &P,
    audit_user_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let row = tx.query("SELECT id,title_id,status FROM finance_charges WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(charge_id).select_one_as::<(i64,i64,String)>().await?.ok_or_else(|| laravel::abort(404))?;
        if !matches!(row.2.as_str(), "criando" | "aguardando_dados" | "pendente" | "confirmado" | "erro") {
            return validation_error("charge", "Esta cobrança não pode ser cancelada.");
        }
        transition_charge_status_tx(tx, firm_id, charge_id, "cancelamento_pendente", None, None).await?;
        tx.query("UPDATE finance_charges SET cancellation_attempts=0,cancellation_next_attempt_at=now(),cancellation_error_code=NULL,updated_at=now() WHERE firm_id=$1 AND id=$2")
            .bind(firm_id)
            .bind(charge_id)
            .update()
            .await?;
        audit(
            tx,
            firm_id,
            audit_user_id,
            "finance.charge.cancelled",
            "FinanceCharge",
            charge_id,
            json!({"kind": "provider_cancel_requested"}),
        )
        .await
    })
    .await
}

pub async fn validate_connection<P: PaymentProvider>(
    firm_id: i64,
    connection_id: i64,
    provider: &P,
) -> laravel::Result<bool> {
    let connection = db::query!("SELECT id,public_id::text AS public_id,firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,provider_account_id,credential_version,status FROM payment_provider_connections WHERE firm_id={firm_id} AND id={connection_id} AND status='active'")
        .select_one_as::<Connection>().await?.ok_or_else(|| laravel::abort(404))?;
    let credentials = credentials(&connection)?;
    if !provider.validate(&credentials, &connection.environment).await? {
        return Ok(false);
    }
    let account_identity = provider.account_identity(&credentials).await?;
    db::query!("UPDATE payment_provider_connections SET provider_account_id={account_identity},updated_at=now() WHERE firm_id={firm_id} AND id={connection_id}")
        .update().await?;
    Ok(true)
}

pub fn credentials(connection: &Connection) -> laravel::Result<Credentials> {
    serde_json::from_str(connection.credentials_encrypted.as_str()).map_err(Into::into)
}

pub async fn create_connection(
    firm_id: i64,
    provider: &str,
    environment: &str,
    mut credentials: Credentials,
    account_id: i64,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<(i64, String)> {
    if provider != "asaas" {
        return validation_error("provider", "A integração Efí estará disponível em breve.");
    }
    if !matches!(environment, "sandbox" | "producao") {
        return validation_error("environment", "Selecione um ambiente válido.");
    }
    credentials.environment = environment.to_owned();
    let credentials = crypt::encrypt_string(&serde_json::to_string(&credentials)?)?;
    let webhook_token = uuid::Uuid::new_v4().to_string();
    let token_encrypted = crypt::encrypt_string(&webhook_token)?;
    let (id, reveal_id) = db::transaction(async |tx| {
        ensure_account(tx, firm_id, account_id).await?;
        let id = tx.query("INSERT INTO payment_provider_connections(firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,created_by) VALUES($1,$2,$3,$4,$5,$6,$7) RETURNING id")
            .bind(firm_id).bind(provider).bind(environment).bind(credentials).bind(token_encrypted).bind(account_id).bind(created_by)
            .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
        audit(tx, firm_id, audit_user_id, "finance.payment_connection.created", "PaymentProviderConnection", id, json!({"kind": provider})).await?;
        let reveal_id = store_secret_reveal_tx(tx, firm_id, id, audit_user_id, &webhook_token).await?;
        Ok((id, reveal_id))
    }).await
        ?;
    Ok((id, reveal_id))
}

pub async fn update_settlement_account(
    firm_id: i64,
    connection_id: i64,
    account_id: i64,
    user_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SELECT id FROM payment_provider_connections WHERE firm_id=$1 AND id=$2 FOR UPDATE").bind(firm_id).bind(connection_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        ensure_account(tx, firm_id, account_id).await?;
        tx.query("UPDATE payment_provider_connections SET settlement_account_id=$1,updated_at=now() WHERE firm_id=$2 AND id=$3").bind(account_id).bind(firm_id).bind(connection_id).update().await?;
        audit(tx, firm_id, user_id, "finance.payment_connection.account_updated", "PaymentProviderConnection", connection_id, json!({"account_id": account_id})).await
    }).await
}

pub async fn ensure_settlement_account_exists(firm_id: i64, account_id: i64) -> laravel::Result<()> {
    let account = db::query!("SELECT kind,active FROM finance_accounts WHERE firm_id={firm_id} AND id={account_id}")
        .select_one_as::<(String, bool)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if account.0 != "banco" || !account.1 {
        return validation_error(
            "settlement_account_id",
            "Selecione uma conta bancária ativa para os recebimentos.",
        );
    }
    Ok(())
}

pub async fn rotate_connection_credentials(
    firm_id: i64,
    connection_id: i64,
    mut credentials: Credentials,
    provider_account_id: &str,
    user_id: i64,
) -> laravel::Result<String> {
    let connection = db::query!("SELECT id,public_id::text AS public_id,firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,provider_account_id,credential_version,status FROM payment_provider_connections WHERE firm_id={firm_id} AND id={connection_id}")
        .select_one_as::<Connection>().await?.ok_or_else(|| laravel::abort(404))?;
    if connection.provider != "asaas" {
        return validation_error("provider", "A integração Efí estará disponível em breve.");
    }
    credentials.environment = connection.environment.clone();
    let encrypted_credentials = crypt::encrypt_string(&serde_json::to_string(&credentials)?)?;
    let token = uuid::Uuid::new_v4().to_string();
    let encrypted_token = crypt::encrypt_string(&token)?;
    let reveal_id = db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        let old_identity = tx.query("SELECT provider_account_id FROM payment_provider_connections WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(connection_id).scalar::<Option<String>>().await?.flatten().ok_or_else(|| laravel::abort(404))?;
        let account_changed = old_identity != provider_account_id;
        if account_changed {
            let has_nonfinal = tx.query("SELECT EXISTS(SELECT 1 FROM finance_charges WHERE firm_id=$1 AND connection_id=$2 AND status NOT IN ('recebido','pago_simulado','cancelado','pago_apos_cancelamento','refundado'))")
                .bind(firm_id).bind(connection_id).scalar::<bool>().await?.unwrap_or(false);
            if has_nonfinal {
                return validation_error("api_key", "A nova chave pertence a outra conta e há cobranças ainda não finalizadas.");
            }
            tx.query("UPDATE firms SET boleto_liberado=FALSE,boleto_confirmed_on=NULL,boleto_confirmation_reference=NULL,boleto_settings_verified_on=NULL,boleto_settings_reference=NULL,boleto_dashboard_verified_on=NULL,boleto_dashboard_reference=NULL,boleto_serasa_verified_on=NULL,boleto_serasa_reference=NULL WHERE id=$1")
                .bind(firm_id).update().await?;
        }
        tx.query("UPDATE payment_provider_connections SET credentials_encrypted=$1,webhook_token_encrypted=$2,provider_account_id=$3,credential_version=credential_version+1,status='active',credentials_updated_at=now(),updated_at=now() WHERE firm_id=$4 AND id=$5")
            .bind(encrypted_credentials).bind(encrypted_token).bind(provider_account_id).bind(firm_id).bind(connection_id).update().await?;
        audit(tx, firm_id, user_id, "finance.payment_connection.rotated", "PaymentProviderConnection", connection_id, json!({"provider": "asaas", "account_changed": account_changed})).await?;
        store_secret_reveal_tx(tx, firm_id, connection_id, user_id, &token).await
    }).await?;
    Ok(reveal_id)
}

pub async fn regenerate_webhook_token(firm_id: i64, connection_id: i64, user_id: i64) -> laravel::Result<String> {
    let token = uuid::Uuid::new_v4().to_string();
    let encrypted_token = crypt::encrypt_string(&token)?;
    db::transaction(async |tx| {
        tx.query("SELECT id FROM payment_provider_connections WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id)
            .bind(connection_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        tx.query("UPDATE payment_provider_connections SET webhook_token_encrypted=$1,updated_at=now() WHERE firm_id=$2 AND id=$3")
            .bind(encrypted_token)
            .bind(firm_id)
            .bind(connection_id)
            .update()
            .await?;
        audit(
            tx,
            firm_id,
            user_id,
            "finance.payment_connection.token_regenerated",
            "PaymentProviderConnection",
            connection_id,
            json!({"kind": "webhook_token"}),
        )
        .await?;
        store_secret_reveal_tx(tx, firm_id, connection_id, user_id, &token).await
    })
    .await
}

async fn store_secret_reveal_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    connection_id: i64,
    actor_user_id: i64,
    secret: &str,
) -> laravel::Result<String> {
    let id = uuid::Uuid::new_v4().to_string();
    let encrypted = crypt::encrypt_string(secret)?;
    tx.query("INSERT INTO payment_secret_reveals(id,firm_id,connection_id,actor_user_id,secret_encrypted) VALUES($1::uuid,$2,$3,$4,$5)")
        .bind(id.as_str())
        .bind(firm_id)
        .bind(connection_id)
        .bind(actor_user_id)
        .bind(encrypted.as_str())
        .insert()
        .await?;
    Ok(id)
}

pub async fn consume_secret_reveal(
    firm_id: i64,
    actor_user_id: i64,
    reveal_id: &str,
) -> laravel::Result<(String, String)> {
    uuid::Uuid::parse_str(reveal_id).map_err(|_| laravel::abort(404))?;
    db::transaction(async |tx| {
        let row = tx.query("UPDATE payment_secret_reveals r SET consumed_at=now() FROM payment_provider_connections p WHERE r.firm_id=$1 AND r.id=$2::uuid AND r.actor_user_id=$3 AND r.consumed_at IS NULL AND r.expires_at>now() AND p.firm_id=r.firm_id AND p.id=r.connection_id RETURNING r.secret_encrypted,p.public_id::text")
            .bind(firm_id)
            .bind(reveal_id)
            .bind(actor_user_id)
            .select_one_as::<(Encrypted<String>,String)>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        Ok((row.0.as_str().to_owned(), row.1))
    })
    .await
}

pub async fn disconnect_connection(firm_id: i64, connection_id: i64, user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SELECT id FROM payment_provider_connections WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id)
            .bind(connection_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        tx.query(
            "UPDATE payment_provider_connections SET status='disconnected',updated_at=now() WHERE firm_id=$1 AND id=$2",
        )
        .bind(firm_id)
        .bind(connection_id)
        .update()
        .await?;
        audit(
            tx,
            firm_id,
            user_id,
            "finance.payment_connection.disconnected",
            "PaymentProviderConnection",
            connection_id,
            json!({}),
        )
        .await
    })
    .await
}

pub struct BoletoAttestations<'a> {
    pub provider_confirmed: bool,
    pub provider_on: &'a str,
    pub provider_reference: &'a str,
    pub settings_verified: bool,
    pub settings_on: &'a str,
    pub settings_reference: &'a str,
    pub dashboard_verified: bool,
    pub dashboard_on: &'a str,
    pub dashboard_reference: &'a str,
    pub serasa_verified: bool,
    pub serasa_on: &'a str,
    pub serasa_reference: &'a str,
}

pub async fn record_boleto_attestations(
    firm_id: i64,
    attestations: BoletoAttestations<'_>,
    user_id: i64,
) -> laravel::Result<()> {
    let references = [
        ("provider_reference", attestations.provider_reference),
        ("settings_reference", attestations.settings_reference),
        ("dashboard_reference", attestations.dashboard_reference),
        ("serasa_reference", attestations.serasa_reference),
    ];
    if !attestations.provider_confirmed
        || !attestations.settings_verified
        || !attestations.dashboard_verified
        || !attestations.serasa_verified
    {
        return validation_error(
            "attestations",
            "Confirme as quatro verificações antes de liberar boletos em produção.",
        );
    }
    for (field, reference) in references {
        if reference.trim().is_empty() || reference.chars().count() > 120 {
            return validation_error(
                field,
                "Informe uma referência de até 120 caracteres para cada verificação.",
            );
        }
    }
    db::transaction(async |tx| {
        tx.query("UPDATE firms SET boleto_liberado=TRUE,boleto_confirmed_on=$1::date,boleto_confirmation_reference=$2,boleto_settings_verified_on=$3::date,boleto_settings_reference=$4,boleto_dashboard_verified_on=$5::date,boleto_dashboard_reference=$6,boleto_serasa_verified_on=$7::date,boleto_serasa_reference=$8 WHERE id=$9")
            .bind(attestations.provider_on).bind(attestations.provider_reference.trim())
            .bind(attestations.settings_on).bind(attestations.settings_reference.trim())
            .bind(attestations.dashboard_on).bind(attestations.dashboard_reference.trim())
            .bind(attestations.serasa_on).bind(attestations.serasa_reference.trim()).bind(firm_id).update().await?;
        audit(tx, firm_id, user_id, "finance.payment_boleto.released", "Firm", firm_id, json!({"kind": "full_provider_safety_attestation"})).await
    }).await
}

pub async fn save_payer_document(
    firm_id: i64,
    contact_id: i64,
    kind: &str,
    document: &str,
    updated_by: i64,
    audit_user_id: i64,
) -> laravel::Result<()> {
    let normalized: String = document
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|character| character.to_ascii_uppercase())
        .collect();
    if !valid_brazilian_document(kind, &normalized) {
        return validation_error("document", "Informe um CPF ou CNPJ válido.");
    }
    let encrypted = crypt::encrypt_string(&normalized)?;
    db::transaction(async |tx| {
        tx.query("SELECT id FROM contacts WHERE firm_id=$1 AND id=$2 FOR SHARE").bind(firm_id).bind(contact_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        tx.query("INSERT INTO finance_contact_documents(firm_id,contact_id,document_kind,document_encrypted,updated_by) VALUES($1,$2,$3,$4,$5) ON CONFLICT(firm_id,contact_id) DO UPDATE SET document_kind=EXCLUDED.document_kind,document_encrypted=EXCLUDED.document_encrypted,updated_by=EXCLUDED.updated_by,updated_at=now()")
            .bind(firm_id).bind(contact_id).bind(kind).bind(encrypted).bind(updated_by).insert().await?;
        audit(tx, firm_id, audit_user_id, "finance.payer_document.updated", "Contact", contact_id, json!({"kind": kind})).await
    }).await
}

fn valid_brazilian_document(kind: &str, digits: &str) -> bool {
    if kind == "cpf" && digits.len() == 11 && digits.bytes().all(|digit| digit.is_ascii_digit()) {
        if digits.bytes().all(|digit| digit == digits.as_bytes()[0]) {
            return false;
        }
        let numbers = digits.bytes().map(|digit| i32::from(digit - b'0')).collect::<Vec<_>>();
        let first = (0..9).map(|index| numbers[index] * (10 - index as i32)).sum::<i32>() % 11;
        let first = if first < 2 { 0 } else { 11 - first };
        let second = (0..10).map(|index| numbers[index] * (11 - index as i32)).sum::<i32>() % 11;
        let second = if second < 2 { 0 } else { 11 - second };
        return numbers[9] == first && numbers[10] == second;
    }
    if kind == "cnpj" && digits.len() == 14 {
        let bytes = digits.as_bytes();
        if !bytes[..12].iter().all(u8::is_ascii_alphanumeric) || !bytes[12..].iter().all(u8::is_ascii_digit) {
            return false;
        }
        if bytes.iter().all(|byte| byte == &bytes[0]) {
            return false;
        }
        let check_digit = |body: &[u8]| -> Option<u8> {
            let weights: &[i32] = match body.len() {
                12 => &[5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2],
                13 => &[6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2],
                _ => return None,
            };
            let sum = body.iter().zip(weights).try_fold(0_i32, |sum, (byte, weight)| {
                let value = match byte {
                    b'0'..=b'9' => i32::from(*byte - b'0'),
                    b'A'..=b'Z' => i32::from(*byte - b'0'),
                    _ => return None,
                };
                sum.checked_add(value * weight)
            })?;
            let remainder = sum % 11;
            Some(if remainder < 2 { 0 } else { (11 - remainder) as u8 })
        };
        let Some(first) = check_digit(&bytes[..12]) else {
            return false;
        };
        let Some(second) = check_digit(&bytes[..13]) else {
            return false;
        };
        return bytes[12] == b'0' + first && bytes[13] == b'0' + second;
    }
    false
}

pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let connections = tx.query("SELECT id,firm_id,credentials_encrypted,webhook_token_encrypted FROM payment_provider_connections ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>,Encrypted<String>)>().await?;
        let mut count = 0;
        for (id, firm_id, credentials, token) in connections {
            let credentials_value = if credentials.uses_previous_key() { Some(crypt::encrypt_string(credentials.as_str())?) } else { None };
            let token_value = if token.uses_previous_key() { Some(crypt::encrypt_string(token.as_str())?) } else { None };
            if credentials_value.is_some() || token_value.is_some() {
                tx.query("UPDATE payment_provider_connections SET credentials_encrypted=COALESCE($1,credentials_encrypted),webhook_token_encrypted=COALESCE($2,webhook_token_encrypted) WHERE firm_id=$3 AND id=$4")
                    .bind(credentials_value).bind(token_value).bind(firm_id).bind(id).update().await?;
                count += 1;
            }
        }
        let documents = tx.query("SELECT firm_id,contact_id,document_encrypted FROM finance_contact_documents ORDER BY firm_id,contact_id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (firm_id, contact_id, document) in documents {
            if document.uses_previous_key() {
                tx.query("UPDATE finance_contact_documents SET document_encrypted=$1 WHERE firm_id=$2 AND contact_id=$3")
                    .bind(crypt::encrypt_string(document.as_str())?).bind(firm_id).bind(contact_id).update().await?;
                count += 1;
            }
        }
        let charges = tx.query("SELECT id,firm_id,payment_payload_encrypted,payment_line_encrypted,payer_name_encrypted,payer_document_encrypted FROM finance_charges ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Option<Encrypted<String>>,Option<Encrypted<String>>,Option<Encrypted<String>>,Option<Encrypted<String>>)>().await?;
        for (id, firm_id, payload, line, payer_name, payer_document) in charges {
            let payload = payload.filter(Encrypted::uses_previous_key).map(|value| crypt::encrypt_string(value.as_str())).transpose()?;
            let line = line.filter(Encrypted::uses_previous_key).map(|value| crypt::encrypt_string(value.as_str())).transpose()?;
            let payer_name = payer_name.filter(Encrypted::uses_previous_key).map(|value| crypt::encrypt_string(value.as_str())).transpose()?;
            let payer_document = payer_document.filter(Encrypted::uses_previous_key).map(|value| crypt::encrypt_string(value.as_str())).transpose()?;
            if payload.is_some() || line.is_some() || payer_name.is_some() || payer_document.is_some() {
                tx.query("UPDATE finance_charges SET payment_payload_encrypted=COALESCE($1,payment_payload_encrypted),payment_line_encrypted=COALESCE($2,payment_line_encrypted),payer_name_encrypted=COALESCE($3,payer_name_encrypted),payer_document_encrypted=COALESCE($4,payer_document_encrypted) WHERE firm_id=$5 AND id=$6")
                    .bind(payload).bind(line).bind(payer_name).bind(payer_document).bind(firm_id).bind(id).update().await?;
                count += 1;
            }
        }
        let inbox = tx.query("SELECT id,firm_id,payload_encrypted FROM payment_webhook_inbox ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (id, firm_id, payload) in inbox {
            if payload.uses_previous_key() {
                tx.query("UPDATE payment_webhook_inbox SET payload_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(crypt::encrypt_string(payload.as_str())?).bind(firm_id).bind(id).update().await?;
                count += 1;
            }
        }
        let reveals = tx.query("SELECT id::text,secret_encrypted FROM payment_secret_reveals ORDER BY id FOR UPDATE")
            .select_as::<(String,Encrypted<String>)>().await?;
        for (id, secret) in reveals {
            if secret.uses_previous_key() {
                tx.query("UPDATE payment_secret_reveals SET secret_encrypted=$1 WHERE id=$2::uuid")
                    .bind(crypt::encrypt_string(secret.as_str())?).bind(id).update().await?;
                count += 1;
            }
        }
        Ok(count)
    }).await
}

pub async fn submit_webhook(public_id: &str, token: &str, payload: Value) -> laravel::Result<()> {
    let connection = authenticate_webhook(public_id, token).await?;
    receive_webhook(&connection, payload).await
}

pub async fn authenticate_webhook(public_id: &str, token: &str) -> laravel::Result<Connection> {
    let connection = db::query!("SELECT id,public_id::text AS public_id,firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,provider_account_id,credential_version,status FROM payment_provider_connections WHERE public_id::text={public_id}")
        .select_one_as::<Connection>().await?.ok_or_else(|| laravel::abort(401))?;
    if connection.provider != "asaas" || !constant_time_token_eq(connection.webhook_token_encrypted.as_str(), token) {
        return Err(laravel::abort(401));
    }
    Ok(connection)
}

pub async fn receive_webhook(connection: &Connection, payload: Value) -> laravel::Result<()> {
    let Some(event_id) = payload.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()) else {
        return Err(laravel::abort(400));
    };
    let encrypted = crypt::encrypt_string(&serde_json::to_string(&payload)?)?;
    db::query!("INSERT INTO payment_webhook_inbox(firm_id,connection_id,provider,provider_event_id,payload_encrypted) VALUES({connection.firm_id},{connection.id},{connection.provider},{event_id},{encrypted}) ON CONFLICT(firm_id,provider,provider_event_id) DO NOTHING").insert().await?;
    Ok(())
}

pub async fn process_webhook_inbox<P: PaymentProvider>(provider: &P, limit: i64) -> laravel::Result<usize> {
    let ids = db::transaction(async |tx| {
        tx.query(
            "WITH picked AS (
              SELECT id FROM payment_webhook_inbox
              WHERE (status='pendente' AND next_attempt_at<=now())
                 OR (status='processando' AND processing_lease_until<=now())
              ORDER BY received_at,id LIMIT $1 FOR UPDATE SKIP LOCKED
            )
            UPDATE payment_webhook_inbox i SET status='processando',claim_token=gen_random_uuid(),processing_lease_until=now()+interval '5 minutes'
            FROM picked WHERE i.id=picked.id RETURNING i.id,i.claim_token::text",
        )
        .bind(limit)
        .select_as::<(i64, String)>()
        .await
    })
    .await?;
    let mut processed = 0;
    for (id, claim_token) in ids {
        match process_webhook(id, &claim_token, provider).await {
            Ok(()) => processed += 1,
            Err(code) => {
                let terminal = matches!(
                    code.as_str(),
                    "wrong_firm" | "amount_mismatch" | "currency_mismatch" | "missing_charge"
                );
                record_webhook_failure(id, &claim_token, &code, terminal).await?;
            }
        }
    }
    Ok(processed)
}

pub async fn process_pending_cancellations<P: PaymentProvider>(provider: &P, limit: i64) -> laravel::Result<usize> {
    let ids = db::transaction(async |tx| {
        tx.query(
            "WITH picked AS (
                SELECT id FROM finance_charges
                WHERE status='cancelamento_pendente' AND cancellation_next_attempt_at<=now()
                  AND (cancellation_lease_until IS NULL OR cancellation_lease_until<=now())
                  AND (provider_creation_lease_until IS NULL OR provider_creation_lease_until<=now())
                ORDER BY cancellation_next_attempt_at,id LIMIT $1 FOR UPDATE SKIP LOCKED
            )
            UPDATE finance_charges c SET cancellation_lease_until=now()+interval '5 minutes',cancellation_claim_token=gen_random_uuid(),updated_at=now()
            FROM picked WHERE c.id=picked.id RETURNING c.id,c.cancellation_claim_token::text",
        )
        .bind(limit)
        .select_as::<(i64,String)>()
        .await
    })
    .await?;
    let mut processed = 0;
    for (charge_id, claim_token) in ids {
        let charge = db::query!("SELECT firm_id,connection_id,provider_charge_id,external_reference,status FROM finance_charges WHERE id={charge_id}")
            .select_one_as::<(i64,i64,Option<String>,Option<String>,String)>().await?;
        let Some((firm_id, connection_id, provider_charge_id, external_reference, status)) = charge else {
            continue;
        };
        if status != "cancelamento_pendente" {
            continue;
        }
        let connection = db::query!("SELECT id,public_id::text AS public_id,firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,provider_account_id,credential_version,status FROM payment_provider_connections WHERE firm_id={firm_id} AND id={connection_id}")
            .select_one_as::<Connection>().await?;
        let Some(connection) = connection else {
            record_cancellation_failure(firm_id, charge_id, &claim_token, "connection_missing").await?;
            continue;
        };
        let credentials = match credentials(&connection) {
            Ok(credentials) => credentials,
            Err(_) => {
                record_cancellation_failure(firm_id, charge_id, &claim_token, "credential_error").await?;
                continue;
            }
        };
        let provider_charge_id = match provider_charge_id {
            Some(id) => Some(id),
            None => match external_reference.as_deref() {
                Some(reference) => match provider.find_charge_by_reference(&credentials, reference).await {
                    Ok(found) => found.map(|charge| charge.id),
                    Err(_) => {
                        record_cancellation_failure(firm_id, charge_id, &claim_token, "lookup_error").await?;
                        continue;
                    }
                },
                None => None,
            },
        };
        if let Some(provider_charge_id) = provider_charge_id.as_deref() {
            db::query!("UPDATE finance_charges SET provider_charge_id=COALESCE(provider_charge_id,{provider_charge_id}) WHERE firm_id={firm_id} AND id={charge_id} AND cancellation_claim_token={claim_token}::uuid AND status='cancelamento_pendente'")
                .update().await?;
            if provider.cancel_charge(&credentials, provider_charge_id).await.is_err() {
                record_cancellation_failure(firm_id, charge_id, &claim_token, "provider_cancel_error").await?;
                continue;
            }
        }
        if complete_cancellation(firm_id, charge_id, &claim_token).await? {
            processed += 1;
        }
    }
    Ok(processed)
}

async fn record_cancellation_failure(
    firm_id: i64,
    charge_id: i64,
    claim_token: &str,
    code: &str,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let attempts = tx.query("SELECT cancellation_attempts FROM finance_charges WHERE firm_id=$1 AND id=$2 AND status='cancelamento_pendente' AND cancellation_claim_token=$3::uuid FOR UPDATE")
            .bind(firm_id).bind(charge_id).bind(claim_token).scalar::<i16>().await?;
        let Some(attempts) = attempts else { return Ok(()) };
        let next = if attempts >= 7 { "erro" } else { "cancelamento_pendente" };
        transition_charge_status_tx(tx, firm_id, charge_id, next, None, Some(code)).await?;
        tx.query("UPDATE finance_charges SET cancellation_attempts=LEAST(cancellation_attempts+1,8),cancellation_error_code=$1,cancellation_lease_until=NULL,cancellation_claim_token=NULL,cancellation_next_attempt_at=now()+make_interval(secs => LEAST(3600,30*power(2,LEAST(cancellation_attempts,7)))::int),updated_at=now() WHERE firm_id=$2 AND id=$3 AND cancellation_claim_token=$4::uuid AND status=$5")
            .bind(code).bind(firm_id).bind(charge_id).bind(claim_token).bind(next).update().await?;
        Ok(())
    }).await
}

async fn complete_cancellation(firm_id: i64, charge_id: i64, claim_token: &str) -> laravel::Result<bool> {
    db::transaction(async |tx| {
        let claimed = !tx.query("SELECT id FROM finance_charges WHERE firm_id=$1 AND id=$2 AND cancellation_claim_token=$3::uuid AND status='cancelamento_pendente' AND cancellation_lease_until>now() FOR UPDATE")
            .bind(firm_id).bind(charge_id).bind(claim_token).select_as::<(i64,)>().await?.is_empty();
        if !claimed { return Ok(false); }
        transition_charge_status_tx(tx, firm_id, charge_id, "cancelado", None, None).await?;
        tx.query("UPDATE finance_charges SET cancellation_lease_until=NULL,cancellation_claim_token=NULL,cancellation_error_code=NULL,updated_at=now() WHERE firm_id=$1 AND id=$2 AND cancellation_claim_token=$3::uuid AND status='cancelado'")
            .bind(firm_id).bind(charge_id).bind(claim_token).update().await?;
        Ok(true)
    }).await
}

async fn process_webhook<P: PaymentProvider>(inbox_id: i64, claim_token: &str, provider: &P) -> Result<(), String> {
    let inbox = db::query!("SELECT id,firm_id,connection_id,provider,provider_event_id,payload_encrypted FROM payment_webhook_inbox WHERE id={inbox_id} AND status='processando' AND claim_token={claim_token}::uuid AND processing_lease_until>now()")
        .select_one_as::<(i64,i64,i64,String,String,Encrypted<String>)>().await
        .map_err(|_| "database_error".to_owned())?;
    let Some((_, firm_id, connection_id, provider_name, _, encrypted_payload)) = inbox else {
        return Ok(());
    };
    let payload: Value = serde_json::from_str(encrypted_payload.as_str()).map_err(|_| "invalid_payload".to_owned())?;
    let event = payload.get("event").and_then(Value::as_str).unwrap_or_default();
    let payment = payload.get("payment").cloned().unwrap_or(Value::Null);
    let billing_type = payment.get("billingType").and_then(Value::as_str).unwrap_or_default();
    if event == "PAYMENT_RECEIVED_IN_CASH" || (event == "PAYMENT_RECEIVED" && billing_type == "RECEIVED_IN_CASH") {
        record_webhook_result(inbox_id, claim_token, "ignorado", None)
            .await
            .map_err(|_| "database_error".to_owned())?;
        return Ok(());
    }
    let event_charge_id = payment.get("id").and_then(Value::as_str);
    let external_reference = payment.get("externalReference").and_then(Value::as_str);
    if event_charge_id.is_none() && external_reference.is_none() {
        record_webhook_result(inbox_id, claim_token, "ignorado", None)
            .await
            .map_err(|_| "database_error".to_owned())?;
        return Ok(());
    }
    let charge = db::query!("SELECT id,title_id,amount_cents,kind,status,external_reference,provider_charge_id FROM finance_charges WHERE firm_id={firm_id} AND connection_id={connection_id} AND provider={provider_name} AND (({event_charge_id}::text IS NOT NULL AND provider_charge_id={event_charge_id}) OR ({external_reference}::text IS NOT NULL AND external_reference={external_reference})) ORDER BY id DESC LIMIT 1")
        .select_one_as::<(i64,i64,i64,String,String,Option<String>,Option<String>)>().await.map_err(|_| "database_error".to_owned())?;
    let Some((charge_id, title_id, amount_cents, kind, charge_status, saved_external_reference, saved_provider_id)) =
        charge
    else {
        return Err("wrong_firm".to_owned());
    };
    let connection = db::query!("SELECT id,public_id::text AS public_id,firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,provider_account_id,credential_version,status FROM payment_provider_connections WHERE firm_id={firm_id} AND id={connection_id} AND provider={provider_name}")
        .select_one_as::<Connection>().await.map_err(|_| "database_error".to_owned())?
        .ok_or_else(|| "wrong_firm".to_owned())?;

    // Sandbox webhook events are simulations only: they never settle titles, create ledger entries, or create tasks.
    if connection.environment == "sandbox" {
        let sandbox_status = match event {
            "PAYMENT_RECEIVED" => Some("pago_simulado"),
            "PAYMENT_CONFIRMED" => Some("confirmado"),
            "PAYMENT_REFUNDED"
            | "PAYMENT_PARTIALLY_REFUNDED"
            | "PAYMENT_REFUND_IN_PROGRESS"
            | "PAYMENT_REFUND_DENIED"
            | "PAYMENT_RECEIVED_IN_CASH_UNDONE"
            | "PAYMENT_CHARGEBACK_REQUESTED"
            | "PAYMENT_CHARGEBACK_DISPUTE"
            | "PAYMENT_AWAITING_CHARGEBACK_REVERSAL" => Some("refundado"),
            "PAYMENT_DELETED" => Some("cancelado"),
            _ => None,
        };
        db::transaction(async |tx| {
            tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
                .bind(firm_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
            require_webhook_claim_tx(tx, inbox_id, claim_token).await?;
            if let Some(status) = sandbox_status {
                transition_charge_status_tx(tx, firm_id, charge_id, status, event_charge_id, None).await?;
            }
            tx.query("UPDATE payment_webhook_inbox SET status=$1,charge_id=$2,attempts=attempts+1,processed_at=now(),processing_lease_until=NULL,claim_token=NULL,last_error_code=NULL WHERE id=$3 AND claim_token=$4::uuid AND status='processando' AND processing_lease_until>now()")
                .bind(if sandbox_status.is_some() { "processado" } else { "ignorado" }).bind(charge_id).bind(inbox_id).bind(claim_token).update().await?;
            Ok(())
        }).await.map_err(|_| "database_error".to_owned())?;
        return Ok(());
    }

    match event {
        "PAYMENT_CONFIRMED" => {
            db::transaction(async |tx| {
                tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
                    .bind(firm_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
                require_webhook_claim_tx(tx, inbox_id, claim_token).await?;
                transition_charge_status_tx(tx, firm_id, charge_id, "confirmado", event_charge_id, None).await?;
                tx.query("UPDATE payment_webhook_inbox SET status='processado',charge_id=$1,attempts=attempts+1,processed_at=now(),processing_lease_until=NULL,claim_token=NULL,last_error_code=NULL WHERE id=$2 AND claim_token=$3::uuid AND status='processando' AND processing_lease_until>now()")
                    .bind(charge_id).bind(inbox_id).bind(claim_token).update().await?;
                Ok(())
            }).await.map_err(|_| "database_error".to_owned())?;
            return Ok(());
        }
        "PAYMENT_REFUNDED"
        | "PAYMENT_PARTIALLY_REFUNDED"
        | "PAYMENT_REFUND_IN_PROGRESS"
        | "PAYMENT_REFUND_DENIED"
        | "PAYMENT_RECEIVED_IN_CASH_UNDONE"
        | "PAYMENT_CHARGEBACK_REQUESTED"
        | "PAYMENT_CHARGEBACK_DISPUTE"
        | "PAYMENT_AWAITING_CHARGEBACK_REVERSAL" => {
            let provider_payment_id = event_charge_id
                .or(saved_provider_id.as_deref())
                .or(external_reference)
                .unwrap_or_default();
            create_refund_review_task(
                firm_id,
                connection_id,
                charge_id,
                inbox_id,
                claim_token,
                provider_payment_id,
                event,
            )
            .await
            .map_err(|_| "database_error".to_owned())?;
            return Ok(());
        }
        "PAYMENT_RECEIVED" => {}
        _ => {
            record_webhook_result(inbox_id, claim_token, "ignorado", None)
                .await
                .map_err(|_| "database_error".to_owned())?;
            return Ok(());
        }
    }

    // A settled or cancelled title cannot receive a ledger posting. If the signed event amount
    // matches our charge, route it to manual reconciliation before a provider cancellation can
    // make the re-fetched status look like a transient failure.
    let paid_gross_cents = payment
        .get("value")
        .and_then(value_cents)
        .ok_or_else(|| "amount_mismatch".to_owned())?;
    if paid_gross_cents < amount_cents {
        return Err("amount_mismatch".to_owned());
    }
    if payment
        .get("currency")
        .and_then(Value::as_str)
        .is_some_and(|currency| currency != "BRL")
    {
        return Err("currency_mismatch".to_owned());
    }
    if let Some(provider_payment_id) = event_charge_id.or(saved_provider_id.as_deref()) {
        let already_booked = db::query!("SELECT EXISTS(SELECT 1 FROM finance_charge_settlements WHERE firm_id={firm_id} AND provider={provider_name} AND provider_payment_id={provider_payment_id} AND kind='receipt')")
            .scalar::<bool>()
            .await
            .map_err(|_| "database_error".to_owned())?
            .unwrap_or(false);
        if already_booked {
            db::transaction(async |tx| {
                require_webhook_claim_tx(tx, inbox_id, claim_token).await?;
                tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
                    .bind(firm_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
                transition_charge_status_tx(tx, firm_id, charge_id, "recebido", Some(provider_payment_id), None).await?;
                tx.query("UPDATE payment_webhook_inbox SET status='processado',charge_id=$1,attempts=attempts+1,processed_at=now(),processing_lease_until=NULL,claim_token=NULL,last_error_code=NULL WHERE id=$2 AND claim_token=$3::uuid AND status='processando' AND processing_lease_until>now()")
                    .bind(charge_id).bind(inbox_id).bind(claim_token).update().await?;
                Ok(())
            })
            .await
            .map_err(|_| "database_error".to_owned())?;
            return Ok(());
        }
    }
    let reconciliation_payment_id = event_charge_id
        .or(saved_provider_id.as_deref())
        .or(external_reference)
        .unwrap_or_default();
    let requires_reconciliation = db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        require_webhook_claim_tx(tx, inbox_id, claim_token).await?;
        let title = tx
            .query("SELECT amount_cents,status FROM finance_titles WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id)
            .bind(title_id)
            .select_one_as::<(i64, String)>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let paid = tx
            .query("SELECT COALESCE(sum(principal_cents),0)::bigint FROM finance_title_settlements WHERE firm_id=$1 AND title_id=$2 AND reversed_by_entry_id IS NULL")
            .bind(firm_id)
            .bind(title_id)
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        let remaining = title.0.checked_sub(paid).unwrap_or(0);
        tx.query("SELECT id FROM finance_charges WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id)
            .bind(charge_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        let late_after_cancellation = matches!(charge_status.as_str(), "cancelado" | "cancelamento_pendente" | "pago_apos_cancelamento");
        if title.1 == "cancelado"
            || !matches!(title.1.as_str(), "aberto" | "parcial")
            || amount_cents > remaining
            || late_after_cancellation
        {
            create_reconciliation_task_tx(
                tx,
                firm_id,
                connection_id,
                charge_id,
                inbox_id,
                claim_token,
                reconciliation_payment_id,
                &provider_name,
                "reconcile_unmatched_receipt",
                late_after_cancellation,
            )
            .await?;
            Ok(true)
        } else {
            Ok(false)
        }
    })
    .await
    .map_err(|_| "database_error".to_owned())?;
    if requires_reconciliation {
        return Ok(());
    }

    let credentials = credentials(&connection).map_err(|_| "credential_error".to_owned())?;
    let resolved_charge_id = match event_charge_id.or(saved_provider_id.as_deref()) {
        Some(id) => id.to_owned(),
        None => match saved_external_reference.as_deref() {
            Some(reference) => provider
                .find_charge_by_reference(&credentials, reference)
                .await
                .map_err(|_| "provider_unavailable".to_owned())?
                .map(|charge| charge.id)
                .ok_or_else(|| "missing_charge".to_owned())?,
            None => return Err("missing_charge".to_owned()),
        },
    };
    let provider_charge_id = resolved_charge_id.as_str();
    let checked = provider
        .get_charge(&credentials, provider_charge_id)
        .await
        .map_err(|_| "provider_unavailable".to_owned())?;
    if checked.id != provider_charge_id || checked.amount_cents != amount_cents {
        return Err("amount_mismatch".into());
    }
    if checked.external_reference.as_deref() != saved_external_reference.as_deref() {
        return Err("amount_mismatch".into());
    }
    if saved_provider_id.as_deref().is_some_and(|id| id != provider_charge_id) {
        return Err("amount_mismatch".into());
    }
    if checked.currency != "BRL"
        || payment
            .get("currency")
            .and_then(Value::as_str)
            .is_some_and(|currency| currency != "BRL")
    {
        return Err("currency_mismatch".into());
    }
    if checked.status != "RECEIVED" {
        return Err("provider_not_received".into());
    }
    if payment.get("value").and_then(value_cents) != Some(paid_gross_cents) {
        return Err("amount_mismatch".into());
    }
    let payment_id = checked
        .payment_id
        .as_deref()
        .ok_or_else(|| "missing_payment_id".to_owned())?;
    let paid_on = checked
        .paid_on
        .as_deref()
        .map(|value| value.get(..10).unwrap_or(value))
        .filter(|value| value.len() == 10)
        .ok_or_else(|| "missing_payment_date".to_owned())?;
    let net_cents = checked.net_cents.ok_or_else(|| "missing_net_value".to_owned())?;
    let account_id = connection
        .settlement_account_id
        .ok_or_else(|| "missing_account".to_owned())?;
    let (created_by, user_id) = db::query!("SELECT created_by,user_id FROM payment_provider_connections p JOIN firm_user fu ON fu.firm_id=p.firm_id AND fu.id=p.created_by WHERE p.firm_id={firm_id} AND p.id={connection_id}")
        .select_one_as::<(i64,i64)>().await.map_err(|_| "database_error".to_owned())?
        .ok_or_else(|| "wrong_firm".to_owned())?;
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        require_webhook_claim_tx(tx, inbox_id, claim_token).await?;
        let settlement = finance::settle_provider_charge_in_transaction(
            tx,
            firm_id,
            title_id,
            finance::NewSettlement {
                account_id,
                principal_cents: amount_cents,
                acrescimo_cents: paid_gross_cents - amount_cents,
                desconto_cents: 0,
                paid_on,
                created_by,
                audit_user_id: user_id,
            },
            finance::ProviderSettlement { provider: &provider_name, provider_payment_id: payment_id, charge_id, net_cents },
        )
        .await?;
        if let finance::ProviderSettlementOutcome::RequiresReconciliation {
            late_after_cancellation,
        } = settlement
        {
            create_reconciliation_task_tx(
                tx,
                firm_id,
                connection_id,
                charge_id,
                inbox_id,
                claim_token,
                payment_id,
                &provider_name,
                "reconcile_unmatched_receipt",
                late_after_cancellation,
            )
            .await?;
            return Ok(());
        }
        transition_charge_status_tx(tx, firm_id, charge_id, "recebido", Some(provider_charge_id), None).await?;
        tx.query("UPDATE payment_webhook_inbox SET status='processado',charge_id=$1,attempts=attempts+1,processed_at=now(),processing_lease_until=NULL,claim_token=NULL,last_error_code=NULL WHERE id=$2 AND claim_token=$3::uuid AND status='processando' AND processing_lease_until>now()")
            .bind(charge_id).bind(inbox_id).bind(claim_token).update().await?;
        Ok(())
    }).await.map_err(|_| "database_error".to_owned())?;
    let _ = kind;
    Ok(())
}

fn value_cents(value: &Value) -> Option<i64> {
    let value = value.as_number()?.to_string();
    decimal_json_cents(&value)
}

fn decimal_json_cents(value: &str) -> Option<i64> {
    let (mantissa, exponent) = match value.find(['e', 'E']) {
        Some(index) => (&value[..index], value[index + 1..].parse::<i32>().ok()?),
        None => (value, 0),
    };
    if mantissa.starts_with('-') {
        return None;
    }
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let digits = format!("{whole}{fraction}");
    let decimal_places = i32::try_from(fraction.len()).ok()?.checked_sub(exponent)?;
    let cents_shift = 2_i32.checked_sub(decimal_places)?;
    let scaled = if cents_shift >= 0 {
        let zeros = usize::try_from(cents_shift).ok()?;
        if zeros > 18 {
            return None;
        }
        format!("{digits}{}", "0".repeat(zeros))
    } else {
        let truncate = usize::try_from(-cents_shift).ok()?;
        if truncate >= digits.len() {
            if digits.bytes().any(|byte| byte != b'0') {
                return None;
            }
            return Some(0);
        }
        let split_at = digits.len() - truncate;
        if digits[split_at..].bytes().any(|byte| byte != b'0') {
            return None;
        }
        digits[..split_at].to_owned()
    };
    scaled.parse::<i64>().ok()
}

async fn record_webhook_result(
    inbox_id: i64,
    claim_token: &str,
    status: &str,
    code: Option<&str>,
) -> laravel::Result<()> {
    db::query!("UPDATE payment_webhook_inbox SET status={status},attempts=attempts+1,processed_at=now(),processing_lease_until=NULL,claim_token=NULL,last_error_code={code} WHERE id={inbox_id} AND status='processando' AND claim_token={claim_token}::uuid AND processing_lease_until>now()")
        .update().await?;
    Ok(())
}

async fn record_webhook_failure(inbox_id: i64, claim_token: &str, code: &str, terminal: bool) -> laravel::Result<()> {
    db::query!("UPDATE payment_webhook_inbox SET attempts=LEAST(attempts+1,8),status=CASE WHEN {terminal} OR attempts>=7 THEN 'erro' ELSE 'pendente' END,last_error_code={code},processing_lease_until=NULL,claim_token=NULL,next_attempt_at=now()+make_interval(secs => LEAST(3600,30*power(2,LEAST(attempts,7)))::int) WHERE id={inbox_id} AND status='processando' AND claim_token={claim_token}::uuid AND processing_lease_until>now()")
        .update().await?;
    Ok(())
}

async fn require_webhook_claim_tx(
    tx: &mut AnyTransaction<'_>,
    inbox_id: i64,
    claim_token: &str,
) -> laravel::Result<()> {
    tx.query("SELECT id FROM payment_webhook_inbox WHERE id=$1 AND status='processando' AND claim_token=$2::uuid AND processing_lease_until>now() FOR UPDATE")
        .bind(inbox_id)
        .bind(claim_token)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(409))?;
    Ok(())
}

async fn create_refund_review_task(
    firm_id: i64,
    connection_id: i64,
    charge_id: i64,
    inbox_id: i64,
    claim_token: &str,
    provider_payment_id: &str,
    event_kind: &str,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
            .bind(firm_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        require_webhook_claim_tx(tx, inbox_id, claim_token).await?;
        let user_id = payment_task_actor(tx, firm_id, connection_id).await?;
        create_idempotent_payment_task(tx, firm_id, connection_id, charge_id, provider_payment_id, event_kind, user_id,
            "Revisar estorno de cobrança recebida", "Estorno, estorno parcial ou contestação do provedor: revisar manualmente a baixa financeira.").await?;
        transition_charge_status_tx(tx, firm_id, charge_id, "refundado", None, None).await?;
        audit(tx, firm_id, user_id, "finance.charge.refund_received", "FinanceCharge", charge_id, json!({"kind": "refund"})).await?;
        tx.query("UPDATE payment_webhook_inbox SET status='processado',charge_id=$1,attempts=attempts+1,processed_at=now(),processing_lease_until=NULL,claim_token=NULL,last_error_code=NULL WHERE id=$2 AND claim_token=$3::uuid AND status='processando' AND processing_lease_until>now()")
            .bind(charge_id).bind(inbox_id).bind(claim_token).update().await?;
        Ok(())
    }).await
}

async fn payment_task_actor(tx: &mut AnyTransaction<'_>, firm_id: i64, connection_id: i64) -> laravel::Result<i64> {
    tx.query("SELECT fu.user_id FROM payment_provider_connections p JOIN firm_user fu ON fu.firm_id=p.firm_id AND fu.id=p.created_by WHERE p.firm_id=$1 AND p.id=$2")
        .bind(firm_id).bind(connection_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))
}

#[allow(clippy::too_many_arguments)]
async fn create_idempotent_payment_task(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    connection_id: i64,
    charge_id: i64,
    provider_payment_id: &str,
    task_kind: &str,
    actor_id: i64,
    title: &str,
    description: &str,
) -> laravel::Result<()> {
    let provider = tx
        .query("SELECT provider FROM payment_provider_connections WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(connection_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let task_id = tx.query("INSERT INTO tasks(firm_id,area,title,description,status,priority,created_by_id,created_at,updated_at) VALUES($1,'adm',$2,$3,'todo','high',$4,now(),now()) RETURNING id")
        .bind(firm_id).bind(title).bind(description).bind(actor_id).insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
    let linked_task = tx.query("INSERT INTO payment_event_tasks(firm_id,provider,provider_payment_id,task_kind,task_id,charge_id) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(firm_id,charge_id,task_kind) DO NOTHING RETURNING task_id")
        .bind(firm_id).bind(provider.as_str()).bind(provider_payment_id).bind(task_kind).bind(task_id).bind(charge_id).select_one_as::<(i64,)>().await?;
    if linked_task.is_none() {
        tx.query("DELETE FROM tasks WHERE firm_id=$1 AND id=$2")
            .bind(firm_id)
            .bind(task_id)
            .delete()
            .await?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn create_reconciliation_task_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    connection_id: i64,
    charge_id: i64,
    inbox_id: i64,
    claim_token: &str,
    provider_payment_id: &str,
    provider: &str,
    event_kind: &str,
    late_after_cancellation: bool,
) -> laravel::Result<()> {
    require_webhook_claim_tx(tx, inbox_id, claim_token).await?;
    let actor_id = payment_task_actor(tx, firm_id, connection_id).await?;
    create_idempotent_payment_task(
        tx,
        firm_id,
        connection_id,
        charge_id,
        provider_payment_id,
        event_kind,
        actor_id,
        "Pagamento recebido sem título em aberto — conciliar",
        "O provedor informou um recebimento sem título em aberto. Concilie manualmente; nenhum lançamento foi criado.",
    )
    .await?;
    transition_charge_status_tx(
        tx,
        firm_id,
        charge_id,
        if late_after_cancellation {
            "pago_apos_cancelamento"
        } else {
            "requer_conciliacao"
        },
        None,
        None,
    )
    .await?;
    tx.query("UPDATE payment_webhook_inbox SET status='requer_conciliacao',charge_id=$1,attempts=attempts+1,processed_at=now(),processing_lease_until=NULL,claim_token=NULL,last_error_code=NULL WHERE id=$2 AND claim_token=$3::uuid AND status='processando' AND processing_lease_until>now()")
        .bind(charge_id).bind(inbox_id).bind(claim_token).update().await?;
    audit(
        tx,
        firm_id,
        actor_id,
        "finance.charge.reconciliation_required",
        "FinanceCharge",
        charge_id,
        json!({"kind": "received_without_open_title", "provider": provider}),
    )
    .await?;
    Ok(())
}

pub fn constant_time_token_eq(expected: &str, actual: &str) -> bool {
    let mut expected_mac = HmacSha256::new_from_slice(b"actaz-payment-webhook-token-check-v1").expect("valid HMAC key");
    expected_mac.update(expected.as_bytes());
    let expected_mac = expected_mac.finalize().into_bytes();
    let mut actual_mac = HmacSha256::new_from_slice(b"actaz-payment-webhook-token-check-v1").expect("valid HMAC key");
    actual_mac.update(actual.as_bytes());
    actual_mac.verify_slice(&expected_mac).is_ok()
}

fn map_charge_status(status: &str) -> &'static str {
    match status {
        "CONFIRMED" => "confirmado",
        "RECEIVED" => "recebido",
        "REFUNDED" | "CHARGEBACK_REQUESTED" | "CHARGEBACK_DISPUTE" => "refundado",
        "DELETED" | "CANCELED" => "cancelado",
        _ => "pendente",
    }
}

fn next_charge_status(current: &str, proposed: &str) -> String {
    match current {
        "recebido" => {
            if proposed == "refundado" {
                "refundado".to_owned()
            } else {
                "recebido".to_owned()
            }
        }
        "pago_simulado" => "pago_simulado".to_owned(),
        "pago_apos_cancelamento" => "pago_apos_cancelamento".to_owned(),
        "refundado" => "refundado".to_owned(),
        "requer_conciliacao" => "requer_conciliacao".to_owned(),
        "cancelado" => {
            if proposed == "recebido" || proposed == "pago_apos_cancelamento" {
                "pago_apos_cancelamento".to_owned()
            } else {
                "cancelado".to_owned()
            }
        }
        "cancelamento_pendente" => match proposed {
            "cancelado" => "cancelado".to_owned(),
            "erro" => "erro".to_owned(),
            "recebido" | "pago_apos_cancelamento" => "pago_apos_cancelamento".to_owned(),
            _ => "cancelamento_pendente".to_owned(),
        },
        "confirmado" => match proposed {
            "criando" | "aguardando_dados" | "pendente" | "erro" => "confirmado".to_owned(),
            _ => proposed.to_owned(),
        },
        "pendente" => match proposed {
            "criando" | "aguardando_dados" | "erro" => "pendente".to_owned(),
            _ => proposed.to_owned(),
        },
        "aguardando_dados" => match proposed {
            "criando" | "erro" => "aguardando_dados".to_owned(),
            _ => proposed.to_owned(),
        },
        _ => proposed.to_owned(),
    }
}

pub(crate) async fn transition_charge_status_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    charge_id: i64,
    proposed: &str,
    provider_charge_id: Option<&str>,
    error_code: Option<&str>,
) -> laravel::Result<String> {
    let current = tx
        .query("SELECT status,provider_charge_id FROM finance_charges WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(charge_id)
        .select_one_as::<(String, Option<String>)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if let (Some(saved), Some(received)) = (current.1.as_deref(), provider_charge_id)
        && saved != received
    {
        return Err(laravel::abort(409));
    }
    let next = next_charge_status(&current.0, proposed);
    tx.query("UPDATE finance_charges SET status=$1,provider_charge_id=COALESCE(provider_charge_id,$2),last_error_code=COALESCE($3,last_error_code),updated_at=now() WHERE firm_id=$4 AND id=$5")
        .bind(&next)
        .bind(provider_charge_id)
        .bind(error_code)
        .bind(firm_id)
        .bind(charge_id)
        .update()
        .await?;
    Ok(next)
}

pub(crate) async fn cancel_title_charges_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    title_id: i64,
) -> laravel::Result<()> {
    let charge_ids = tx.query("SELECT id FROM finance_charges WHERE firm_id=$1 AND title_id=$2 AND status IN ('criando','aguardando_dados','pendente','confirmado','erro') ORDER BY id FOR UPDATE")
        .bind(firm_id).bind(title_id).select_as::<(i64,)>().await?;
    for (charge_id,) in charge_ids {
        transition_charge_status_tx(tx, firm_id, charge_id, "cancelamento_pendente", None, None).await?;
        tx.query("UPDATE finance_charges SET cancellation_attempts=0,cancellation_next_attempt_at=now(),cancellation_error_code=NULL,updated_at=now() WHERE firm_id=$1 AND id=$2 AND status='cancelamento_pendente'")
            .bind(firm_id).bind(charge_id).update().await?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn persist_provider_charge_id<P: PaymentProvider>(
    firm_id: i64,
    connection_id: i64,
    charge_id: i64,
    credential_version: i64,
    provider_charge: &ProviderCharge,
    proposed_status: &str,
    provider: &P,
    credentials: &Credentials,
) -> laravel::Result<bool> {
    let version_matches = db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        let current_version = tx
            .query("SELECT credential_version FROM payment_provider_connections WHERE firm_id=$1 AND id=$2 FOR SHARE")
            .bind(firm_id)
            .bind(connection_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let charge_version = tx
            .query("SELECT credential_version_snapshot FROM finance_charges WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id)
            .bind(charge_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let version_matches = current_version == credential_version && charge_version == credential_version;
        let proposed = if version_matches {
            proposed_status
        } else {
            "erro"
        };
        transition_charge_status_tx(
            tx,
            firm_id,
            charge_id,
            proposed,
            Some(&provider_charge.id),
            (!version_matches).then_some("credentials_rotated_during_creation"),
        )
        .await?;
        tx.query("UPDATE finance_charges SET provider_creation_lease_until=NULL,credential_version_snapshot=CASE WHEN $1 THEN $2 ELSE credential_version_snapshot END WHERE firm_id=$3 AND id=$4")
            .bind(version_matches)
            .bind(credential_version)
            .bind(firm_id)
            .bind(charge_id)
            .update()
            .await?;
        Ok(version_matches)
    })
    .await?;
    if !version_matches {
        let _ = provider.cancel_charge(credentials, &provider_charge.id).await;
    }
    Ok(version_matches)
}

async fn set_charge_failed(firm_id: i64, charge_id: i64, _error_code: &str) -> laravel::Result<()> {
    let error_code = _error_code;
    db::transaction(async |tx| {
        transition_charge_status_tx(tx, firm_id, charge_id, "erro", None, Some(error_code)).await?;
        tx.query("UPDATE finance_charges SET provider_creation_lease_until=NULL WHERE firm_id=$1 AND id=$2")
            .bind(firm_id)
            .bind(charge_id)
            .update()
            .await?;
        Ok(())
    })
    .await?;
    Ok(())
}

async fn ensure_account(tx: &mut AnyTransaction<'_>, firm_id: i64, account_id: i64) -> laravel::Result<()> {
    let account = tx
        .query("SELECT kind,active FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(account_id)
        .select_one_as::<(String, bool)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if account.0 != "banco" || !account.1 {
        return validation_error("account_id", "Selecione uma conta bancária ativa para os recebimentos.");
    }
    Ok(())
}

async fn audit(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    user_id: i64,
    action: &str,
    subject_type: &str,
    subject_id: i64,
    metadata: Value,
) -> laravel::Result<()> {
    tx.query("INSERT INTO activity_log(firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES($1,$2,$3,$4,$5,$6,now())")
        .bind(firm_id).bind(user_id).bind(action).bind(subject_type).bind(subject_id).bind(metadata).insert().await?;
    Ok(())
}

fn validation_error<T>(field: &str, message: &str) -> laravel::Result<T> {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    Err(errors.into())
}

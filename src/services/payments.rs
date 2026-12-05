//! Firm-owned boleto and Pix provider connections, charges, and webhook inbox.
use std::future::Future;
use std::pin::Pin;
use std::sync::OnceLock;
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
    pub title_id: i64,
    pub amount_cents: i64,
    pub due_on: String,
    pub kind: String,
    pub description: String,
    pub payer: Payer,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ProviderCharge {
    pub id: String,
    pub status: String,
    pub currency: String,
    pub amount_cents: i64,
    pub net_cents: Option<i64>,
    pub payment_id: Option<String>,
    pub paid_on: Option<String>,
    pub payment_payload: Option<String>,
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
}

#[derive(Clone, Default)]
pub struct FakeProvider {
    pub charges: Arc<Mutex<Vec<ProviderCharge>>>,
    pub requests: Arc<Mutex<Vec<NewCharge>>>,
    pub get_failures_remaining: Arc<Mutex<u8>>,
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
        Box::pin(async move {
            let mut guard = charges.lock().expect("payment fake mutex poisoned");
            let result = ProviderCharge {
                id: format!("fake-{}", guard.len() + 1),
                status: "PENDING".into(),
                currency: "BRL".into(),
                amount_cents: charge.amount_cents,
                net_cents: None,
                payment_id: None,
                paid_on: None,
                payment_payload: Some("fake-payment-payload".into()),
            };
            requests
                .lock()
                .expect("payment fake requests mutex poisoned")
                .push(charge.clone());
            guard.push(result.clone());
            Ok(result)
        })
    }

    fn get_charge<'a>(
        &'a self,
        _credentials: &'a Credentials,
        charge_id: &'a str,
    ) -> BoxFuture<'a, laravel::Result<ProviderCharge>> {
        let charges = Arc::clone(&self.charges);
        let failures = Arc::clone(&self.get_failures_remaining);
        Box::pin(async move {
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
        Box::pin(async move {
            if let Some(charge) = charges
                .lock()
                .expect("payment fake mutex poisoned")
                .iter_mut()
                .find(|charge| charge.id == charge_id)
            {
                charge.status = "CANCELED".into();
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
                .await?;
            if !customer_response.successful() {
                return Err(laravel::abort(502));
            }
            let customer: Value = customer_response.json()?;
            let Some(customer_id) = customer.get("id").and_then(Value::as_str) else {
                return Err(laravel::abort(502));
            };
            let value = decimal_value(charge.amount_cents)?;
            let payload = json!({
                "customer": customer_id,
                "billingType": if charge.kind == "boleto" { "BOLETO" } else { "PIX" },
                "value": value,
                "dueDate": charge.due_on,
                "description": charge.description,
                "externalReference": format!("actaz-finance-charge-{}", charge.local_charge_id),
                "fine": {"value": 0, "type": "FIXED"},
                "interest": {"value": 0}
            });
            let response = client::post(format!("{base}/payments"))
                .header("access_token", &credentials.api_key)
                .timeout(15.seconds())
                .json(payload)
                .await?;
            if !response.successful() {
                return Err(laravel::abort(502));
            }
            let created: Value = response.json()?;
            let Some(id) = created.get("id").and_then(Value::as_str) else {
                return Err(laravel::abort(502));
            };
            let mut result = provider_charge(&created)?;
            result.payment_payload = if charge.kind == "pix" {
                let qr = client::get(format!("{base}/payments/{id}/pixQrCode"))
                    .header("access_token", &credentials.api_key)
                    .timeout(15.seconds())
                    .await?;
                if !qr.successful() {
                    return Err(laravel::abort(502));
                }
                let qr: Value = qr.json()?;
                qr.get("payload").and_then(Value::as_str).map(str::to_owned)
            } else {
                created
                    .get("bankSlipUrl")
                    .and_then(Value::as_str)
                    .or_else(|| created.get("invoiceUrl").and_then(Value::as_str))
                    .map(str::to_owned)
            };
            Ok(result)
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
                .await?;
            if !response.successful() {
                return Err(laravel::abort(502));
            }
            provider_charge(&response.json()?)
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
                .await?;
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
                .await?;
            Ok(response.successful())
        })
    }
}

fn base_url(environment: &str) -> &'static str {
    if environment == "sandbox" {
        "https://api-sandbox.asaas.com/v3"
    } else {
        "https://api.asaas.com/v3"
    }
}

fn decimal_value(cents: i64) -> laravel::Result<Value> {
    serde_json::from_str(&format!("{}.{:02}", cents / 100, cents.abs() % 100)).map_err(Into::into)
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
    pub status: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct Charge {
    pub id: i64,
    pub title_id: i64,
    pub kind: String,
    pub amount_cents: String,
    pub due_on: String,
    pub status: String,
    pub generic_description: String,
    pub payment_payload: Option<String>,
}

#[derive(Debug, FromRow)]
struct StoredCharge {
    id: i64,
    title_id: i64,
    kind: String,
    amount_cents: i64,
    due_on: String,
    status: String,
    generic_description: String,
    payment_payload_encrypted: Option<Encrypted<String>>,
}

pub async fn connection(firm_id: i64) -> laravel::Result<Option<Connection>> {
    db::query!("SELECT id, public_id::text AS public_id, firm_id, provider, environment, credentials_encrypted, webhook_token_encrypted, settlement_account_id, status FROM payment_provider_connections WHERE firm_id={firm_id} AND status='active'")
        .select_one_as::<Connection>().await
}

pub async fn charges(firm_id: i64) -> laravel::Result<Vec<Charge>> {
    let rows = db::query!("SELECT id,title_id,kind,amount_cents,due_on::text AS due_on,status,generic_description,payment_payload_encrypted FROM finance_charges WHERE firm_id={firm_id} ORDER BY created_at DESC,id DESC LIMIT 200")
        .select_as::<StoredCharge>().await?;
    rows.into_iter()
        .map(|row| {
            Ok(Charge {
                id: row.id,
                title_id: row.title_id,
                kind: row.kind,
                amount_cents: row.amount_cents.to_string(),
                due_on: row.due_on,
                status: row.status,
                generic_description: row.generic_description,
                payment_payload: row.payment_payload_encrypted.map(|value| value.as_str().to_owned()),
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
    let connection = connection(firm_id).await?.ok_or_else(|| laravel::abort(404))?;
    let credentials = credentials(&connection)?;
    let (charge_id, input) = db::transaction(async |tx| {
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
        let active = tx.query("SELECT EXISTS(SELECT 1 FROM finance_charges WHERE firm_id=$1 AND title_id=$2 AND status IN ('criando','pendente','confirmado'))")
            .bind(firm_id).bind(title_id).scalar::<bool>().await?.unwrap_or(false);
        if active { return validation_error("title_id", "Este título já possui uma cobrança ativa."); }
        let description = format!("Honorários advocatícios — Título nº {title_id} — Ref. {}/{}", &title.4[5..7], &title.4[0..4]);
        let encrypted_payload: Option<String> = None;
        let charge_id = tx.query("INSERT INTO finance_charges(firm_id,connection_id,title_id,provider,kind,amount_cents,due_on,status,payment_payload_encrypted,generic_description) VALUES($1,$2,$3,$4,$5,$6,$7::date,'criando',$8,$9) RETURNING id")
            .bind(firm_id).bind(connection.id).bind(title_id).bind(connection.provider.as_str()).bind(kind).bind(amount_cents).bind(due_on).bind(encrypted_payload).bind(description.as_str())
            .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
        audit(tx, firm_id, audit_user_id, "finance.charge.created", "FinanceCharge", charge_id, json!({"kind": kind})).await?;
        Ok((charge_id, NewCharge {
            local_charge_id: charge_id, title_id, amount_cents, due_on: due_on.to_owned(), kind: kind.to_owned(),
            description, payer: Payer { name, document: document.as_str().to_owned() },
        }))
    }).await?;

    let result = match provider.create_charge(&credentials, &input).await {
        Ok(result) if result.id.is_empty() || result.amount_cents != input.amount_cents || result.currency != "BRL" => {
            set_charge_failed(firm_id, charge_id, "amount_mismatch").await?;
            return validation_error(
                "charge",
                "O provedor retornou dados incompatíveis com a cobrança solicitada.",
            );
        }
        Ok(result) => result,
        Err(error) => {
            set_charge_failed(firm_id, charge_id, "provider_error").await?;
            return Err(error);
        }
    };
    let encrypted_payload = result
        .payment_payload
        .as_deref()
        .map(crypt::encrypt_string)
        .transpose()?;
    db::transaction(async |tx| {
        tx.query("UPDATE finance_charges SET provider_charge_id=$1,status=$2,payment_payload_encrypted=$3,updated_at=now() WHERE firm_id=$4 AND id=$5")
            .bind(&result.id).bind(map_charge_status(&result.status)).bind(encrypted_payload).bind(firm_id).bind(charge_id).update().await?;
        Ok(())
    }).await?;
    Ok(charge_id)
}

pub async fn cancel_charge<P: PaymentProvider>(
    firm_id: i64,
    charge_id: i64,
    provider: &P,
    audit_user_id: i64,
) -> laravel::Result<()> {
    let row = db::query!(
        "SELECT provider_charge_id,connection_id,status FROM finance_charges WHERE firm_id={firm_id} AND id={charge_id}"
    )
    .select_one_as::<(Option<String>, i64, String)>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    if !matches!(row.2.as_str(), "pendente" | "confirmado") {
        return validation_error("charge", "Esta cobrança não pode ser cancelada.");
    }
    let connection = db::query!("SELECT id,public_id::text AS public_id,firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,status FROM payment_provider_connections WHERE firm_id={firm_id} AND id={row.1} AND status='active'")
        .select_one_as::<Connection>().await?.ok_or_else(|| laravel::abort(404))?;
    let provider_id = row.0.ok_or_else(|| laravel::abort(409))?;
    provider.cancel_charge(&credentials(&connection)?, &provider_id).await?;
    db::transaction(async |tx| {
        tx.query("UPDATE finance_charges SET status='cancelado',updated_at=now() WHERE firm_id=$1 AND id=$2")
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
            json!({}),
        )
        .await
    })
    .await
}

pub async fn validate_connection<P: PaymentProvider>(firm_id: i64, provider: &P) -> laravel::Result<bool> {
    let connection = connection(firm_id).await?.ok_or_else(|| laravel::abort(404))?;
    provider
        .validate(&credentials(&connection)?, &connection.environment)
        .await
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
    db::transaction(async |tx| {
        ensure_account(tx, firm_id, account_id).await?;
        let id = tx.query("INSERT INTO payment_provider_connections(firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,created_by) VALUES($1,$2,$3,$4,$5,$6,$7) RETURNING id")
            .bind(firm_id).bind(provider).bind(environment).bind(credentials).bind(token_encrypted).bind(account_id).bind(created_by)
            .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
        audit(tx, firm_id, audit_user_id, "finance.payment_connection.created", "PaymentProviderConnection", id, json!({"kind": provider})).await?;
        Ok((id, webhook_token))
    }).await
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

pub async fn rotate_connection_credentials(
    firm_id: i64,
    connection_id: i64,
    mut credentials: Credentials,
    user_id: i64,
) -> laravel::Result<String> {
    let connection = db::query!("SELECT id,public_id::text AS public_id,firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,status FROM payment_provider_connections WHERE firm_id={firm_id} AND id={connection_id}")
        .select_one_as::<Connection>().await?.ok_or_else(|| laravel::abort(404))?;
    if connection.provider != "asaas" {
        return validation_error("provider", "A integração Efí estará disponível em breve.");
    }
    credentials.environment = connection.environment.clone();
    let encrypted_credentials = crypt::encrypt_string(&serde_json::to_string(&credentials)?)?;
    let token = uuid::Uuid::new_v4().to_string();
    let encrypted_token = crypt::encrypt_string(&token)?;
    db::transaction(async |tx| {
        tx.query("UPDATE payment_provider_connections SET credentials_encrypted=$1,webhook_token_encrypted=$2,status='active',credentials_updated_at=now(),updated_at=now() WHERE firm_id=$3 AND id=$4")
            .bind(encrypted_credentials).bind(encrypted_token).bind(firm_id).bind(connection_id).update().await?;
        audit(tx, firm_id, user_id, "finance.payment_connection.rotated", "PaymentProviderConnection", connection_id, json!({"provider": "asaas"})).await
    }).await?;
    Ok(token)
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
        Ok(())
    })
    .await?;
    Ok(token)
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

pub async fn record_boleto_confirmation(firm_id: i64, on: &str, reference: &str, user_id: i64) -> laravel::Result<()> {
    if reference.trim().is_empty() || reference.chars().count() > 120 {
        return validation_error(
            "boleto_confirmation_reference",
            "Informe a referência do documento (até 120 caracteres).",
        );
    }
    db::transaction(async |tx| {
        tx.query("UPDATE firms SET boleto_liberado=TRUE,boleto_confirmed_on=$1::date,boleto_confirmation_reference=$2 WHERE id=$3")
            .bind(on).bind(reference.trim()).bind(firm_id).update().await?;
        audit(tx, firm_id, user_id, "finance.payment_boleto.released", "Firm", firm_id, json!({"kind": "written_confirmation"})).await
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
        let charges = tx.query("SELECT id,firm_id,payment_payload_encrypted FROM finance_charges WHERE payment_payload_encrypted IS NOT NULL ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (id, firm_id, payload) in charges {
            if payload.uses_previous_key() {
                tx.query("UPDATE finance_charges SET payment_payload_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(crypt::encrypt_string(payload.as_str())?).bind(firm_id).bind(id).update().await?;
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
        Ok(count)
    }).await
}

pub async fn submit_webhook(public_id: &str, token: &str, payload: Value) -> laravel::Result<()> {
    let connection = authenticate_webhook(public_id, token).await?;
    receive_webhook(&connection, payload).await
}

pub async fn authenticate_webhook(public_id: &str, token: &str) -> laravel::Result<Connection> {
    let connection = db::query!("SELECT id,public_id::text AS public_id,firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,status FROM payment_provider_connections WHERE public_id::text={public_id}")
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
    let ids = db::query!("SELECT id FROM payment_webhook_inbox WHERE status='pendente' AND next_attempt_at<=now() ORDER BY received_at,id LIMIT {limit}")
        .select_as::<(i64,)>().await?;
    let mut processed = 0;
    for (id,) in ids {
        match process_webhook(id, provider).await {
            Ok(()) => processed += 1,
            Err(code) => {
                let terminal = matches!(
                    code.as_str(),
                    "wrong_firm" | "amount_mismatch" | "currency_mismatch" | "missing_charge"
                );
                record_webhook_failure(id, &code, terminal).await?;
            }
        }
    }
    Ok(processed)
}

async fn process_webhook<P: PaymentProvider>(inbox_id: i64, provider: &P) -> Result<(), String> {
    let inbox = db::query!("SELECT id,firm_id,connection_id,provider,provider_event_id,payload_encrypted FROM payment_webhook_inbox WHERE id={inbox_id} AND status='pendente'")
        .select_one_as::<(i64,i64,i64,String,String,Encrypted<String>)>().await
        .map_err(|_| "database_error".to_owned())?;
    let Some((_, firm_id, connection_id, provider_name, _, encrypted_payload)) = inbox else {
        return Ok(());
    };
    let payload: Value = serde_json::from_str(encrypted_payload.as_str()).map_err(|_| "invalid_payload".to_owned())?;
    let event = payload.get("event").and_then(Value::as_str).unwrap_or_default();
    if event == "PAYMENT_RECEIVED_IN_CASH" {
        record_webhook_result(inbox_id, "ignorado", None)
            .await
            .map_err(|_| "database_error".to_owned())?;
        return Ok(());
    }
    let payment = payload.get("payment").cloned().unwrap_or(Value::Null);
    let Some(provider_charge_id) = payment.get("id").and_then(Value::as_str) else {
        record_webhook_result(inbox_id, "ignorado", None)
            .await
            .map_err(|_| "database_error".to_owned())?;
        return Ok(());
    };
    let charge = db::query!("SELECT id,title_id,amount_cents,kind,status FROM finance_charges WHERE firm_id={firm_id} AND connection_id={connection_id} AND provider={provider_name} AND provider_charge_id={provider_charge_id}")
        .select_one_as::<(i64,i64,i64,String,String)>().await.map_err(|_| "database_error".to_owned())?;
    let Some((charge_id, title_id, amount_cents, kind, _)) = charge else {
        return Err("wrong_firm".to_owned());
    };
    match event {
        "PAYMENT_CONFIRMED" => {
            db::query!("UPDATE finance_charges SET status='confirmado',updated_at=now() WHERE firm_id={firm_id} AND id={charge_id}")
                .update().await.map_err(|_| "database_error".to_owned())?;
            record_webhook_result(inbox_id, "processado", None)
                .await
                .map_err(|_| "database_error".to_owned())?;
            return Ok(());
        }
        "PAYMENT_REFUNDED" | "PAYMENT_CHARGEBACK_REQUESTED" | "PAYMENT_CHARGEBACK_DISPUTE" => {
            create_refund_review_task(firm_id, connection_id, charge_id, inbox_id)
                .await
                .map_err(|_| "database_error".to_owned())?;
            return Ok(());
        }
        "PAYMENT_RECEIVED" => {}
        _ => {
            record_webhook_result(inbox_id, "ignorado", None)
                .await
                .map_err(|_| "database_error".to_owned())?;
            return Ok(());
        }
    }

    let connection = db::query!("SELECT id,public_id::text AS public_id,firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,status FROM payment_provider_connections WHERE firm_id={firm_id} AND id={connection_id} AND provider={provider_name}")
        .select_one_as::<Connection>().await.map_err(|_| "database_error".to_owned())?
        .ok_or_else(|| "wrong_firm".to_owned())?;
    let credentials = credentials(&connection).map_err(|_| "credential_error".to_owned())?;
    let checked = provider
        .get_charge(&credentials, provider_charge_id)
        .await
        .map_err(|_| "provider_unavailable".to_owned())?;
    if checked.id != provider_charge_id || checked.amount_cents != amount_cents {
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
    if payment.get("value").and_then(value_cents) != Some(amount_cents) {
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
    let result = finance::settle_provider_charge(
        firm_id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: amount_cents,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on,
            created_by,
            audit_user_id: user_id,
        },
        finance::ProviderSettlement {
            provider: &provider_name,
            provider_payment_id: payment_id,
            charge_id,
            net_cents,
        },
    )
    .await;
    if result.is_err() {
        return Err("settlement_failed".into());
    }
    db::transaction(async |tx| {
        tx.query("UPDATE finance_charges SET status='recebido',updated_at=now() WHERE firm_id=$1 AND id=$2")
            .bind(firm_id).bind(charge_id).update().await?;
        tx.query("UPDATE payment_webhook_inbox SET status='processado',attempts=attempts+1,processed_at=now(),last_error_code=NULL WHERE id=$1")
            .bind(inbox_id).update().await?;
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

async fn record_webhook_result(inbox_id: i64, status: &str, code: Option<&str>) -> laravel::Result<()> {
    db::query!("UPDATE payment_webhook_inbox SET status={status},attempts=attempts+1,processed_at=now(),last_error_code={code} WHERE id={inbox_id}").update().await?;
    Ok(())
}

async fn record_webhook_failure(inbox_id: i64, code: &str, terminal: bool) -> laravel::Result<()> {
    db::query!("UPDATE payment_webhook_inbox SET attempts=LEAST(attempts+1,8),status=CASE WHEN {terminal} OR attempts>=7 THEN 'erro' ELSE 'pendente' END,last_error_code={code},next_attempt_at=now()+make_interval(secs => LEAST(3600,30*power(2,LEAST(attempts,7)))::int) WHERE id={inbox_id}").update().await?;
    Ok(())
}

async fn create_refund_review_task(
    firm_id: i64,
    connection_id: i64,
    charge_id: i64,
    inbox_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let user_id = tx.query("SELECT fu.user_id FROM payment_provider_connections p JOIN firm_user fu ON fu.firm_id=p.firm_id AND fu.id=p.created_by WHERE p.firm_id=$1 AND p.id=$2")
            .bind(firm_id).bind(connection_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
        tx.query("UPDATE finance_charges SET status='refundado',updated_at=now() WHERE firm_id=$1 AND id=$2").bind(firm_id).bind(charge_id).update().await?;
        tx.query("INSERT INTO tasks(firm_id,area,title,description,status,priority,created_by_id,created_at,updated_at) VALUES($1,'adm','Revisar estorno de cobrança recebida','Estorno ou contestação do provedor: revisar manualmente a baixa financeira.','todo','high',$2,now(),now())")
            .bind(firm_id).bind(user_id).insert().await?;
        audit(tx, firm_id, user_id, "finance.charge.refund_received", "FinanceCharge", charge_id, json!({"kind": "refund"})).await?;
        tx.query("UPDATE payment_webhook_inbox SET status='processado',attempts=attempts+1,processed_at=now() WHERE id=$1").bind(inbox_id).update().await?;
        Ok(())
    }).await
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

async fn set_charge_failed(firm_id: i64, charge_id: i64, _error_code: &str) -> laravel::Result<()> {
    db::query!("UPDATE finance_charges SET status='erro',updated_at=now() WHERE firm_id={firm_id} AND id={charge_id}")
        .update()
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

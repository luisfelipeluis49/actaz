//! Firm-owned boleto and Pix provider connections, charges, and webhook inbox.
use std::future::Future;
use std::pin::Pin;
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

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
type HmacSha256 = Hmac<Sha256>;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Credentials {
    pub api_key: String,
    pub environment: String,
}

#[derive(Clone, Debug)]
pub struct Payer {
    pub name: String,
    pub document: String,
}

#[derive(Clone, Debug)]
pub struct NewCharge {
    pub local_charge_id: i64,
    pub title_id: i64,
    pub amount_cents: i64,
    pub due_on: String,
    pub kind: String,
    pub description: String,
    pub payer: Payer,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProviderCharge {
    pub id: String,
    pub status: String,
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
}

impl PaymentProvider for FakeProvider {
    fn create_charge<'a>(
        &'a self,
        _credentials: &'a Credentials,
        charge: &'a NewCharge,
    ) -> BoxFuture<'a, laravel::Result<ProviderCharge>> {
        let charges = Arc::clone(&self.charges);
        Box::pin(async move {
            let mut guard = charges.lock().expect("payment fake mutex poisoned");
            let result = ProviderCharge {
                id: format!("fake-{}", guard.len() + 1),
                status: "PENDING".into(),
                amount_cents: charge.amount_cents,
                net_cents: None,
                payment_id: None,
                paid_on: None,
                payment_payload: Some("fake-payment-payload".into()),
            };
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
        Box::pin(async move {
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
    let amount_cents = value
        .get("value")
        .and_then(Value::as_f64)
        .map(|amount| (amount * 100.0).round() as i64)
        .unwrap_or(0);
    let net_cents = value
        .get("netValue")
        .and_then(Value::as_f64)
        .map(|amount| (amount * 100.0).round() as i64);
    Ok(ProviderCharge {
        id: id.to_owned(),
        status: value
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("PENDING")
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
        let title = tx.query("SELECT t.amount_cents,t.status,t.kind,t.due_on::text,t.competence_month::text,l.contact_id,c.name FROM finance_titles t LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id LEFT JOIN contacts c ON c.firm_id=l.firm_id AND c.id=l.contact_id WHERE t.firm_id=$1 AND t.id=$2 FOR UPDATE OF t")
            .bind(firm_id).bind(title_id).select_one_as::<(i64,String,String,String,String,Option<i64>,Option<String>)>().await?.ok_or_else(|| laravel::abort(404))?;
        if title.2 != "receber" || !matches!(title.1.as_str(), "aberto" | "parcial") {
            return validation_error("title_id", "A cobrança só pode ser criada para um título a receber em aberto ou parcial.");
        }
        if kind == "boleto" && connection.environment == "producao" {
            let released = tx.query("SELECT boleto_liberado FROM firms WHERE id=$1").bind(firm_id).scalar::<bool>().await?.unwrap_or(false);
            if !released { return validation_error("kind", "Boleto em produção bloqueado: registre a confirmação escrita do provedor conforme a regra 15 e o ADR 0034."); }
        }
        let Some(contact_id) = title.5 else { return validation_error("title_id", "Este título precisa estar vinculado a um contato cliente."); };
        let Some(name) = title.6 else { return Err(laravel::abort(404)); };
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
        Ok(result) if result.id == "" || result.amount_cents != input.amount_cents => {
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
        audit(tx, firm_id, created_by, "finance.payment_connection.created", "PaymentProviderConnection", id, json!({"provider": provider, "environment": environment})).await?;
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
        audit(tx, firm_id, user_id, "finance.payment_boleto.released", "Firm", firm_id, json!({"confirmed_on": on})).await
    }).await
}

pub async fn save_payer_document(
    firm_id: i64,
    contact_id: i64,
    kind: &str,
    document: &str,
    updated_by: i64,
) -> laravel::Result<()> {
    let digits: String = document.chars().filter(char::is_ascii_digit).collect();
    let expected = if kind == "cpf" {
        11
    } else if kind == "cnpj" {
        14
    } else {
        0
    };
    if digits.len() != expected {
        return validation_error("document", "Informe um CPF ou CNPJ válido.");
    }
    let encrypted = crypt::encrypt_string(&digits)?;
    db::transaction(async |tx| {
        tx.query("SELECT id FROM contacts WHERE firm_id=$1 AND id=$2 FOR SHARE").bind(firm_id).bind(contact_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        tx.query("INSERT INTO finance_contact_documents(firm_id,contact_id,document_kind,document_encrypted,updated_by) VALUES($1,$2,$3,$4,$5) ON CONFLICT(firm_id,contact_id) DO UPDATE SET document_kind=EXCLUDED.document_kind,document_encrypted=EXCLUDED.document_encrypted,updated_by=EXCLUDED.updated_by,updated_at=now()")
            .bind(firm_id).bind(contact_id).bind(kind).bind(encrypted).bind(updated_by).insert().await?;
        audit(tx, firm_id, updated_by, "finance.payer_document.updated", "Contact", contact_id, json!({"kind": kind})).await
    }).await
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
    let connection = db::query!("SELECT id,public_id::text AS public_id,firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,status FROM payment_provider_connections WHERE public_id={public_id} AND status='active'")
        .select_one_as::<Connection>().await?.ok_or_else(|| laravel::abort(401))?;
    let expected = connection.webhook_token_encrypted.as_str();
    if !constant_time_token_eq(expected, token) {
        return Err(laravel::abort(401));
    }
    let Some(event_id) = payload.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()) else {
        return Err(laravel::abort(400));
    };
    let encrypted = crypt::encrypt_string(&serde_json::to_string(&payload)?)?;
    db::query!("INSERT INTO payment_webhook_inbox(firm_id,connection_id,provider,provider_event_id,payload_encrypted) VALUES({connection.firm_id},{connection.id},{connection.provider},{event_id},{encrypted}) ON CONFLICT(firm_id,provider,provider_event_id) DO NOTHING").insert().await?;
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

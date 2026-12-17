use laravel::http::client;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::{BoxFuture, Credentials, NewCharge, PaymentProvider, ProviderCharge, value_cents};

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

pub(super) fn provider_charge(value: &Value) -> laravel::Result<ProviderCharge> {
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

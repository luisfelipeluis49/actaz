use laravel::crypt::Encrypted;
use laravel::db;
use laravel::db::Transaction;
use serde_json::Value;

use super::receipt::process_received;
use super::{
    Connection, PaymentProvider, create_refund_review_task, record_webhook_result, require_webhook_claim_tx,
    transition_charge_status_tx,
};

const REFUND_EVENTS: [&str; 8] = [
    "PAYMENT_REFUNDED",
    "PAYMENT_PARTIALLY_REFUNDED",
    "PAYMENT_REFUND_IN_PROGRESS",
    "PAYMENT_REFUND_DENIED",
    "PAYMENT_RECEIVED_IN_CASH_UNDONE",
    "PAYMENT_CHARGEBACK_REQUESTED",
    "PAYMENT_CHARGEBACK_DISPUTE",
    "PAYMENT_AWAITING_CHARGEBACK_REVERSAL",
];

pub(super) fn db_error<E>(_: E) -> String {
    "database_error".to_owned()
}

/// The claimed inbox row, shared by every step of one webhook delivery.
pub(super) struct Hook<'a> {
    pub(super) inbox_id: i64,
    pub(super) claim_token: &'a str,
    pub(super) firm_id: i64,
    pub(super) connection_id: i64,
    pub(super) provider_name: String,
}

/// The fields of the signed event that routing and checks need.
pub(super) struct Event<'a> {
    pub(super) name: &'a str,
    pub(super) charge_id: Option<&'a str>,
    pub(super) external_reference: Option<&'a str>,
    pub(super) payment: &'a Value,
}

pub(super) struct Charge {
    pub(super) id: i64,
    pub(super) title_id: i64,
    pub(super) amount_cents: i64,
    pub(super) status: String,
    pub(super) external_reference: Option<String>,
    pub(super) provider_id: Option<String>,
}

static NO_PAYMENT: Value = Value::Null;

impl<'a> Event<'a> {
    pub(super) fn from_payload(payload: &'a Value) -> Self {
        let payment = payload.get("payment").unwrap_or(&NO_PAYMENT);
        Self {
            name: payload.get("event").and_then(Value::as_str).unwrap_or_default(),
            charge_id: payment.get("id").and_then(Value::as_str),
            external_reference: payment.get("externalReference").and_then(Value::as_str),
            payment,
        }
    }

    pub(super) fn is_ignorable(&self) -> bool {
        let billing_type = self
            .payment
            .get("billingType")
            .and_then(Value::as_str)
            .unwrap_or_default();
        self.name == "PAYMENT_RECEIVED_IN_CASH"
            || (self.name == "PAYMENT_RECEIVED" && billing_type == "RECEIVED_IN_CASH")
            || (self.charge_id.is_none() && self.external_reference.is_none())
    }

    pub(super) fn currency_differs(&self) -> bool {
        self.payment
            .get("currency")
            .and_then(Value::as_str)
            .is_some_and(|currency| currency != "BRL")
    }

    pub(super) fn paid_cents(&self) -> Option<i64> {
        self.payment.get("value").and_then(value_cents)
    }

    /// The provider payment id we know of, without falling back to the external reference.
    pub(super) fn known_payment_id<'b>(&'b self, charge: &'b Charge) -> Option<&'b str> {
        self.charge_id.or(charge.provider_id.as_deref())
    }
}

pub(super) async fn lock_firm_share_tx(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

pub(super) async fn lock_firm_update_tx(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

pub(super) async fn finish_inbox_tx(
    tx: &mut Transaction<'_>,
    hook: &Hook<'_>,
    status: &str,
    charge_id: i64,
) -> laravel::Result<()> {
    tx.query("UPDATE payment_webhook_inbox SET status=$1,charge_id=$2,attempts=attempts+1,processed_at=now(),processing_lease_until=NULL,claim_token=NULL,last_error_code=NULL WHERE id=$3 AND claim_token=$4::uuid AND status='processando' AND processing_lease_until>now()")
        .bind(status).bind(charge_id).bind(hook.inbox_id).bind(hook.claim_token).update().await?;
    Ok(())
}

pub(super) async fn ignore_webhook(hook: &Hook<'_>) -> Result<(), String> {
    record_webhook_result(hook.inbox_id, hook.claim_token, "ignorado", None)
        .await
        .map_err(db_error)
}

pub(super) async fn process_webhook<P: PaymentProvider>(
    inbox_id: i64,
    claim_token: &str,
    provider: &P,
) -> Result<(), String> {
    let inbox = db::query!("SELECT id,firm_id,connection_id,provider,provider_event_id,payload_encrypted FROM payment_webhook_inbox WHERE id={inbox_id} AND status='processando' AND claim_token={claim_token}::uuid AND processing_lease_until>now()")
        .select_one_as::<(i64,i64,i64,String,String,Encrypted<String>)>().await
        .map_err(db_error)?;
    let Some((_, firm_id, connection_id, provider_name, _, encrypted_payload)) = inbox else {
        return Ok(());
    };
    let hook = Hook {
        inbox_id,
        claim_token,
        firm_id,
        connection_id,
        provider_name,
    };
    let payload: Value = serde_json::from_str(encrypted_payload.as_str()).map_err(|_| "invalid_payload".to_owned())?;
    let event = Event::from_payload(&payload);
    if event.is_ignorable() {
        return ignore_webhook(&hook).await;
    }
    let charge = find_charge(&hook, &event).await?;
    let connection = load_connection(&hook).await?;
    dispatch_event(&hook, &event, &charge, &connection, provider).await
}

async fn dispatch_event<P: PaymentProvider>(
    hook: &Hook<'_>,
    event: &Event<'_>,
    charge: &Charge,
    connection: &Connection,
    provider: &P,
) -> Result<(), String> {
    // Sandbox webhook events are simulations only: they never settle titles, create ledger entries, or create tasks.
    if connection.environment == "sandbox" {
        return process_sandbox_event(hook, event, charge).await;
    }
    if event.name == "PAYMENT_CONFIRMED" {
        return confirm_charge(hook, event, charge).await;
    }
    if REFUND_EVENTS.contains(&event.name) {
        return queue_refund_review(hook, event, charge).await;
    }
    if event.name != "PAYMENT_RECEIVED" {
        return ignore_webhook(hook).await;
    }
    process_received(hook, event, charge, connection, provider).await
}

async fn find_charge(hook: &Hook<'_>, event: &Event<'_>) -> Result<Charge, String> {
    let (firm_id, connection_id, provider_name) = (hook.firm_id, hook.connection_id, &hook.provider_name);
    let (event_charge_id, external_reference) = (event.charge_id, event.external_reference);
    let charge = db::query!("SELECT id,title_id,amount_cents,kind,status,external_reference,provider_charge_id FROM finance_charges WHERE firm_id={firm_id} AND connection_id={connection_id} AND provider={provider_name} AND (({event_charge_id}::text IS NOT NULL AND provider_charge_id={event_charge_id}) OR ({external_reference}::text IS NOT NULL AND external_reference={external_reference})) ORDER BY id DESC LIMIT 1")
        .select_one_as::<(i64,i64,i64,String,String,Option<String>,Option<String>)>().await.map_err(db_error)?;
    let Some((id, title_id, amount_cents, _, status, external_reference, provider_id)) = charge else {
        return Err("wrong_firm".to_owned());
    };
    Ok(Charge {
        id,
        title_id,
        amount_cents,
        status,
        external_reference,
        provider_id,
    })
}

async fn load_connection(hook: &Hook<'_>) -> Result<Connection, String> {
    let (firm_id, connection_id, provider_name) = (hook.firm_id, hook.connection_id, &hook.provider_name);
    db::query!("SELECT id,public_id::text AS public_id,firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,provider_account_id,credential_version,status FROM payment_provider_connections WHERE firm_id={firm_id} AND id={connection_id} AND provider={provider_name}")
        .select_one_as::<Connection>().await.map_err(db_error)?
        .ok_or_else(|| "wrong_firm".to_owned())
}

async fn process_sandbox_event(hook: &Hook<'_>, event: &Event<'_>, charge: &Charge) -> Result<(), String> {
    let sandbox_status = match event.name {
        "PAYMENT_RECEIVED" => Some("pago_simulado"),
        "PAYMENT_CONFIRMED" => Some("confirmado"),
        name if REFUND_EVENTS.contains(&name) => Some("refundado"),
        "PAYMENT_DELETED" => Some("cancelado"),
        _ => None,
    };
    db::transaction(async |tx| {
        lock_firm_share_tx(tx, hook.firm_id).await?;
        require_webhook_claim_tx(tx, hook.inbox_id, hook.claim_token).await?;
        if let Some(status) = sandbox_status {
            transition_charge_status_tx(tx, hook.firm_id, charge.id, status, event.charge_id, None).await?;
        }
        let inbox_status = if sandbox_status.is_some() {
            "processado"
        } else {
            "ignorado"
        };
        finish_inbox_tx(tx, hook, inbox_status, charge.id).await
    })
    .await
    .map_err(db_error)
}

async fn confirm_charge(hook: &Hook<'_>, event: &Event<'_>, charge: &Charge) -> Result<(), String> {
    db::transaction(async |tx| {
        lock_firm_share_tx(tx, hook.firm_id).await?;
        require_webhook_claim_tx(tx, hook.inbox_id, hook.claim_token).await?;
        transition_charge_status_tx(tx, hook.firm_id, charge.id, "confirmado", event.charge_id, None).await?;
        finish_inbox_tx(tx, hook, "processado", charge.id).await
    })
    .await
    .map_err(db_error)
}

async fn queue_refund_review(hook: &Hook<'_>, event: &Event<'_>, charge: &Charge) -> Result<(), String> {
    let provider_payment_id = event
        .known_payment_id(charge)
        .or(event.external_reference)
        .unwrap_or_default();
    create_refund_review_task(
        hook.firm_id,
        hook.connection_id,
        charge.id,
        hook.inbox_id,
        hook.claim_token,
        provider_payment_id,
        event.name,
    )
    .await
    .map_err(db_error)
}

pub(super) fn value_cents(value: &Value) -> Option<i64> {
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

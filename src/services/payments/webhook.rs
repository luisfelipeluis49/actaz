use crate::services::finance;
use laravel::crypt::Encrypted;
use laravel::db::{self};
use serde_json::Value;

use super::{
    Connection, PaymentProvider, create_reconciliation_task_tx, create_refund_review_task, credentials,
    record_webhook_result, require_webhook_claim_tx, transition_charge_status_tx,
};

pub(super) async fn process_webhook<P: PaymentProvider>(
    inbox_id: i64,
    claim_token: &str,
    provider: &P,
) -> Result<(), String> {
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

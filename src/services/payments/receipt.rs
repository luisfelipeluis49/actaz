use crate::services::finance;
use laravel::db;
use laravel::db::Transaction;

use super::webhook::{Charge, Event, Hook, db_error, finish_hook_tx};
use super::{
    Connection, Credentials, PaymentProvider, ProviderCharge, create_reconciliation_task_tx, credentials,
    lock_firm_share_tx, lock_firm_update_tx, require_webhook_claim_tx, transition_charge_status_tx,
};

/// A signed `PAYMENT_RECEIVED` event: validate the amounts, then settle the title or route it to reconciliation.
pub(super) async fn process_received<P: PaymentProvider>(
    hook: &Hook<'_>,
    event: &Event<'_>,
    charge: &Charge,
    connection: &Connection,
    provider: &P,
) -> Result<(), String> {
    let paid_gross_cents = check_signed_amounts(event, charge)?;
    if let Some(provider_payment_id) = event.known_payment_id(charge)
        && receipt_already_booked(hook, provider_payment_id).await?
    {
        return mark_already_booked(hook, charge, provider_payment_id).await;
    }
    if needs_reconciliation(hook, event, charge).await? {
        return Ok(());
    }
    let credentials = credentials(connection).map_err(|_| "credential_error".to_owned())?;
    let provider_charge_id = resolve_provider_charge_id(provider, &credentials, event, charge).await?;
    let checked = provider
        .get_charge(&credentials, &provider_charge_id)
        .await
        .map_err(|_| "provider_unavailable".to_owned())?;
    verify_provider_charge(&checked, &provider_charge_id, event, charge, paid_gross_cents)?;
    settle_received(
        hook,
        connection,
        charge,
        &checked,
        &provider_charge_id,
        paid_gross_cents,
    )
    .await
}

/// A settled or cancelled title cannot receive a ledger posting. If the signed event amount
/// matches our charge, route it to manual reconciliation before a provider cancellation can
/// make the re-fetched status look like a transient failure.
fn check_signed_amounts(event: &Event<'_>, charge: &Charge) -> Result<i64, String> {
    let paid_gross_cents = event.paid_cents().ok_or_else(|| "amount_mismatch".to_owned())?;
    if paid_gross_cents < charge.amount_cents {
        return Err("amount_mismatch".to_owned());
    }
    if event.currency_differs() {
        return Err("currency_mismatch".to_owned());
    }
    Ok(paid_gross_cents)
}

async fn receipt_already_booked(hook: &Hook<'_>, provider_payment_id: &str) -> Result<bool, String> {
    let (firm_id, provider_name) = (hook.firm_id, &hook.provider_name);
    let booked = db::query!("SELECT EXISTS(SELECT 1 FROM finance_charge_settlements WHERE firm_id={firm_id} AND provider={provider_name} AND provider_payment_id={provider_payment_id} AND kind='receipt')")
        .scalar::<bool>()
        .await
        .map_err(db_error)?;
    Ok(booked.unwrap_or(false))
}

async fn mark_already_booked(hook: &Hook<'_>, charge: &Charge, provider_payment_id: &str) -> Result<(), String> {
    db::transaction(async |tx| {
        require_webhook_claim_tx(tx, hook.inbox_id, hook.claim_token).await?;
        lock_firm_share_tx(tx, hook.firm_id).await?;
        transition_charge_status_tx(tx, hook.firm_id, charge.id, "recebido", Some(provider_payment_id), None).await?;
        finish_hook_tx(tx, hook, "processado", charge.id).await
    })
    .await
    .map_err(db_error)
}

async fn create_unmatched_receipt_task_tx(
    tx: &mut Transaction<'_>,
    hook: &Hook<'_>,
    charge: &Charge,
    provider_payment_id: &str,
    late_after_cancellation: bool,
) -> laravel::Result<()> {
    create_reconciliation_task_tx(
        tx,
        hook.firm_id,
        hook.connection_id,
        charge.id,
        hook.inbox_id,
        hook.claim_token,
        provider_payment_id,
        &hook.provider_name,
        "reconcile_unmatched_receipt",
        late_after_cancellation,
    )
    .await
}

/// Locks the title and charge; when a ledger posting is impossible, creates the manual reconciliation task.
async fn needs_reconciliation(hook: &Hook<'_>, event: &Event<'_>, charge: &Charge) -> Result<bool, String> {
    let payment_id = event
        .known_payment_id(charge)
        .or(event.external_reference)
        .unwrap_or_default();
    db::transaction(async |tx| {
        lock_firm_update_tx(tx, hook.firm_id).await?;
        require_webhook_claim_tx(tx, hook.inbox_id, hook.claim_token).await?;
        let title = tx
            .query("SELECT amount_cents,status FROM finance_titles WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(hook.firm_id)
            .bind(charge.title_id)
            .select_one_as::<(i64, String)>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let paid = tx
            .query("SELECT COALESCE(sum(principal_cents),0)::bigint FROM finance_title_settlements WHERE firm_id=$1 AND title_id=$2 AND reversed_by_entry_id IS NULL")
            .bind(hook.firm_id)
            .bind(charge.title_id)
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        let remaining = title.0.checked_sub(paid).unwrap_or(0);
        tx.query("SELECT id FROM finance_charges WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(hook.firm_id)
            .bind(charge.id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        let late = matches!(charge.status.as_str(), "cancelado" | "cancelamento_pendente" | "pago_apos_cancelamento");
        let blocked = !matches!(title.1.as_str(), "aberto" | "parcial") || charge.amount_cents > remaining || late;
        if blocked {
            create_unmatched_receipt_task_tx(tx, hook, charge, payment_id, late).await?;
        }
        Ok(blocked)
    })
    .await
    .map_err(db_error)
}

async fn resolve_provider_charge_id<P: PaymentProvider>(
    provider: &P,
    credentials: &Credentials,
    event: &Event<'_>,
    charge: &Charge,
) -> Result<String, String> {
    if let Some(id) = event.known_payment_id(charge) {
        return Ok(id.to_owned());
    }
    let reference = charge
        .external_reference
        .as_deref()
        .ok_or_else(|| "missing_charge".to_owned())?;
    provider
        .find_charge_by_reference(credentials, reference)
        .await
        .map_err(|_| "provider_unavailable".to_owned())?
        .map(|found| found.id)
        .ok_or_else(|| "missing_charge".to_owned())
}

fn verify_provider_charge(
    checked: &ProviderCharge,
    provider_charge_id: &str,
    event: &Event<'_>,
    charge: &Charge,
    paid_gross_cents: i64,
) -> Result<(), String> {
    let mismatch = checked.id != provider_charge_id
        || checked.amount_cents != charge.amount_cents
        || checked.external_reference.as_deref() != charge.external_reference.as_deref()
        || charge.provider_id.as_deref().is_some_and(|id| id != provider_charge_id);
    if mismatch {
        return Err("amount_mismatch".into());
    }
    if checked.currency != "BRL" || event.currency_differs() {
        return Err("currency_mismatch".into());
    }
    if checked.status != "RECEIVED" {
        return Err("provider_not_received".into());
    }
    if event.paid_cents() != Some(paid_gross_cents) {
        return Err("amount_mismatch".into());
    }
    Ok(())
}

/// The provider-confirmed receipt fields a ledger posting needs.
struct Receipt<'a> {
    payment_id: &'a str,
    paid_on: &'a str,
    net_cents: i64,
    account_id: i64,
}

impl Receipt<'_> {
    /// `booked_on` is the day of the payment, or a later one when that month is closed.
    fn provider_settlement<'b>(
        &'b self,
        hook: &'b Hook<'_>,
        charge: &Charge,
        booked_on: &str,
    ) -> finance::ProviderSettlement<'b> {
        finance::ProviderSettlement {
            provider: &hook.provider_name,
            provider_payment_id: self.payment_id,
            charge_id: charge.id,
            net_cents: self.net_cents,
            paid_on: (booked_on != self.paid_on).then_some(self.paid_on),
        }
    }
}

fn receipt_fields<'a>(checked: &'a ProviderCharge, connection: &Connection) -> Result<Receipt<'a>, String> {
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
    Ok(Receipt {
        payment_id,
        paid_on,
        net_cents,
        account_id,
    })
}

async fn connection_creator(hook: &Hook<'_>) -> Result<(i64, i64), String> {
    let (firm_id, connection_id) = (hook.firm_id, hook.connection_id);
    db::query!("SELECT created_by,user_id FROM payment_provider_connections p JOIN firm_user fu ON fu.firm_id=p.firm_id AND fu.id=p.created_by WHERE p.firm_id={firm_id} AND p.id={connection_id}")
        .select_one_as::<(i64,i64)>().await.map_err(db_error)?
        .ok_or_else(|| "wrong_firm".to_owned())
}

async fn settle_received(
    hook: &Hook<'_>,
    connection: &Connection,
    charge: &Charge,
    checked: &ProviderCharge,
    provider_charge_id: &str,
    paid_gross_cents: i64,
) -> Result<(), String> {
    let receipt = receipt_fields(checked, connection)?;
    let (created_by, user_id) = connection_creator(hook).await?;
    db::transaction(async |tx| {
        lock_firm_update_tx(tx, hook.firm_id).await?;
        require_webhook_claim_tx(tx, hook.inbox_id, hook.claim_token).await?;
        let booked_on = finance::booking_day_tx(tx, hook.firm_id, receipt.paid_on).await?;
        let settlement = finance::NewSettlement {
            account_id: receipt.account_id,
            principal_cents: charge.amount_cents,
            acrescimo_cents: paid_gross_cents - charge.amount_cents,
            desconto_cents: 0,
            paid_on: &booked_on,
            created_by,
            audit_user_id: user_id,
        };
        let outcome = finance::settle_provider_charge_in_transaction(
            tx,
            hook.firm_id,
            charge.title_id,
            settlement,
            receipt.provider_settlement(hook, charge, &booked_on),
        )
        .await?;
        finish_settlement_tx(tx, hook, charge, outcome, receipt.payment_id, provider_charge_id).await
    })
    .await
    .map_err(db_error)
}

async fn finish_settlement_tx(
    tx: &mut Transaction<'_>,
    hook: &Hook<'_>,
    charge: &Charge,
    outcome: finance::ProviderSettlementOutcome,
    payment_id: &str,
    provider_charge_id: &str,
) -> laravel::Result<()> {
    if let finance::ProviderSettlementOutcome::RequiresReconciliation {
        late_after_cancellation,
    } = outcome
    {
        return create_unmatched_receipt_task_tx(tx, hook, charge, payment_id, late_after_cancellation).await;
    }
    transition_charge_status_tx(tx, hook.firm_id, charge.id, "recebido", Some(provider_charge_id), None).await?;
    finish_hook_tx(tx, hook, "processado", charge.id).await
}

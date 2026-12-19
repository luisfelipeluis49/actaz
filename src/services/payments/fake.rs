use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

use super::{BoxFuture, Credentials, NewCharge, PaymentProvider, ProviderCharge};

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

/// Records the charge unless one already exists for the same local id; returns it and whether it is new.
fn register_charge(
    charges: &Mutex<Vec<ProviderCharge>>,
    requests: &Mutex<Vec<NewCharge>>,
    charge: &NewCharge,
) -> (ProviderCharge, bool) {
    let mut guard = charges.lock().expect("payment fake mutex poisoned");
    let existing = requests
        .lock()
        .expect("payment fake requests mutex poisoned")
        .iter()
        .position(|request| request.local_charge_id == charge.local_charge_id);
    if let Some(index) = existing {
        return (guard[index].clone(), false);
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
    (result, true)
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
            let (result, created) = register_charge(&charges, &requests, charge);
            if !created {
                return Ok(result);
            }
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

use laravel::db;

use super::{Connection, Credentials, PaymentProvider, credentials, transition_charge_status_tx};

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
        if cancel_claimed_charge(provider, charge_id, &claim_token).await? {
            processed += 1;
        }
    }
    Ok(processed)
}

/// The lease a worker holds on one charge while it cancels it.
struct Claim<'a> {
    firm_id: i64,
    charge_id: i64,
    token: &'a str,
}

impl Claim<'_> {
    /// Records the failure; the cancellation did not complete.
    async fn fail(&self, code: &str) -> laravel::Result<bool> {
        record_cancellation_failure(self.firm_id, self.charge_id, self.token, code).await?;
        Ok(false)
    }
}

/// (firm, connection, provider charge id, external reference) of a charge still waiting for cancellation.
async fn pending_charge(charge_id: i64) -> laravel::Result<Option<(i64, i64, Option<String>, Option<String>)>> {
    let charge = db::query!("SELECT firm_id,connection_id,provider_charge_id,external_reference,status FROM finance_charges WHERE id={charge_id}")
        .select_one_as::<(i64,i64,Option<String>,Option<String>,String)>().await?;
    Ok(charge.filter(|charge| charge.4 == "cancelamento_pendente").map(
        |(firm_id, connection_id, provider_charge_id, external_reference, _)| {
            (firm_id, connection_id, provider_charge_id, external_reference)
        },
    ))
}

/// Cancels one claimed charge at the provider; returns whether the cancellation completed.
async fn cancel_claimed_charge<P: PaymentProvider>(
    provider: &P,
    charge_id: i64,
    claim_token: &str,
) -> laravel::Result<bool> {
    let Some((firm_id, connection_id, provider_charge_id, external_reference)) = pending_charge(charge_id).await?
    else {
        return Ok(false);
    };
    let claim = Claim {
        firm_id,
        charge_id,
        token: claim_token,
    };
    let connection = db::query!("SELECT id,public_id::text AS public_id,firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,provider_account_id,credential_version,status FROM payment_provider_connections WHERE firm_id={firm_id} AND id={connection_id}")
        .select_one_as::<Connection>().await?;
    let Some(connection) = connection else {
        return claim.fail("connection_missing").await;
    };
    let Ok(credentials) = credentials(&connection) else {
        return claim.fail("credential_error").await;
    };
    let found = find_provider_charge_id(
        provider,
        &credentials,
        provider_charge_id,
        external_reference.as_deref(),
    )
    .await;
    let provider_charge_id = match found {
        Ok(id) => id,
        Err(code) => return claim.fail(code).await,
    };
    if !request_provider_cancel(provider, &claim, &credentials, provider_charge_id.as_deref()).await? {
        return Ok(false);
    }
    complete_cancellation(firm_id, charge_id, claim_token).await
}

/// Stores the provider id and asks the provider to cancel; `false` when the failure was recorded.
async fn request_provider_cancel<P: PaymentProvider>(
    provider: &P,
    claim: &Claim<'_>,
    credentials: &Credentials,
    provider_charge_id: Option<&str>,
) -> laravel::Result<bool> {
    let Some(provider_charge_id) = provider_charge_id else {
        return Ok(true);
    };
    let (firm_id, charge_id, claim_token) = (claim.firm_id, claim.charge_id, claim.token);
    db::query!("UPDATE finance_charges SET provider_charge_id=COALESCE(provider_charge_id,{provider_charge_id}) WHERE firm_id={firm_id} AND id={charge_id} AND cancellation_claim_token={claim_token}::uuid AND status='cancelamento_pendente'")
        .update().await?;
    if provider.cancel_charge(credentials, provider_charge_id).await.is_err() {
        return claim.fail("provider_cancel_error").await;
    }
    Ok(true)
}

/// The stored provider id, or the one found by external reference; `Err` carries the failure code.
async fn find_provider_charge_id<P: PaymentProvider>(
    provider: &P,
    credentials: &Credentials,
    provider_charge_id: Option<String>,
    external_reference: Option<&str>,
) -> Result<Option<String>, &'static str> {
    if provider_charge_id.is_some() {
        return Ok(provider_charge_id);
    }
    let Some(reference) = external_reference else {
        return Ok(None);
    };
    match provider.find_charge_by_reference(credentials, reference).await {
        Ok(found) => Ok(found.map(|charge| charge.id)),
        Err(_) => Err("lookup_error"),
    }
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

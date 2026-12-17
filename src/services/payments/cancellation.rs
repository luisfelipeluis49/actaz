use laravel::db::{self};

use super::{Connection, PaymentProvider, credentials, transition_charge_status_tx};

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

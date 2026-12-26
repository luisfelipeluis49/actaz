use hmac::{KeyInit, Mac};
use laravel::crypt;
use laravel::db::{self, Transaction};
use serde_json::Value;

use super::connections::is_webhook_token;
use super::{Connection, HmacSha256, PaymentProvider, process_webhook};

pub async fn submit_webhook(public_id: &str, token: &str, payload: Value) -> laravel::Result<()> {
    let connection = authenticate_webhook(public_id, token).await?;
    receive_webhook(&connection, payload).await
}

pub async fn authenticate_webhook(public_id: &str, token: &str) -> laravel::Result<Connection> {
    let connection = db::query!("SELECT id,public_id::text AS public_id,firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,provider_account_id,credential_version,status FROM payment_provider_connections WHERE public_id::text={public_id}")
        .select_one_as::<Connection>().await?.ok_or_else(|| laravel::abort(401))?;
    if connection.provider != "asaas" || !is_webhook_token(&connection, token) {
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

pub(super) async fn record_webhook_result(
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

pub(super) async fn require_webhook_claim_tx(
    tx: &mut Transaction<'_>,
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

pub fn constant_time_token_eq(expected: &str, actual: &str) -> bool {
    let mut expected_mac = HmacSha256::new_from_slice(b"actaz-payment-webhook-token-check-v1").expect("valid HMAC key");
    expected_mac.update(expected.as_bytes());
    let expected_mac = expected_mac.finalize().into_bytes();
    let mut actual_mac = HmacSha256::new_from_slice(b"actaz-payment-webhook-token-check-v1").expect("valid HMAC key");
    actual_mac.update(actual.as_bytes());
    actual_mac.verify_slice(&expected_mac).is_ok()
}

pub(super) async fn finish_inbox_tx(
    tx: &mut Transaction<'_>,
    inbox_id: i64,
    claim_token: &str,
    status: &str,
    charge_id: i64,
) -> laravel::Result<()> {
    tx.query("UPDATE payment_webhook_inbox SET status=$1,charge_id=$2,attempts=attempts+1,processed_at=now(),processing_lease_until=NULL,claim_token=NULL,last_error_code=NULL WHERE id=$3 AND claim_token=$4::uuid AND status='processando' AND processing_lease_until>now()")
        .bind(status).bind(charge_id).bind(inbox_id).bind(claim_token).update().await?;
    Ok(())
}

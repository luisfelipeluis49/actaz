use laravel::crypt::Encrypted;
use laravel::db::{self, FromRow};
use serde::Serialize;
use serde_json::json;

use super::{PaymentProvider, audit, credentials, transition_charge_status_tx, validation_error};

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
    pub provider_account_id: Option<String>,
    pub credential_version: i64,
    pub status: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct Charge {
    pub id: i64,
    pub title_id: i64,
    #[serde(skip)]
    pub legal_case_id: Option<i64>,
    pub kind: String,
    pub amount_cents: String,
    pub due_on: String,
    pub status: String,
    pub generic_description: String,
    pub payment_payload: Option<String>,
    pub payment_line: Option<String>,
    pub contributions_not_calculated: bool,
}

#[derive(Debug, FromRow)]
struct StoredCharge {
    id: i64,
    title_id: i64,
    legal_case_id: Option<i64>,
    kind: String,
    amount_cents: i64,
    due_on: String,
    status: String,
    generic_description: String,
    payment_payload_encrypted: Option<Encrypted<String>>,
    payment_line_encrypted: Option<Encrypted<String>>,
    contributions_not_calculated: bool,
}

pub async fn connection(firm_id: i64) -> laravel::Result<Option<Connection>> {
    db::query!("SELECT id, public_id::text AS public_id, firm_id, provider, environment, credentials_encrypted, webhook_token_encrypted, settlement_account_id, provider_account_id, credential_version, status FROM payment_provider_connections WHERE firm_id={firm_id} AND status='active'")
        .select_one_as::<Connection>().await
}

pub async fn charges(firm_id: i64) -> laravel::Result<Vec<Charge>> {
    let rows = db::query!(
        "SELECT c.id,c.title_id,l.legal_case_id,c.kind,c.amount_cents,c.due_on::text AS due_on,c.status,
         c.generic_description,c.payment_payload_encrypted,c.payment_line_encrypted,
         EXISTS (SELECT 1 FROM invoices i WHERE i.firm_id=c.firm_id AND i.receivable_title_id=c.title_id AND NOT i.contributions_calculated AND i.typed_withheld_cents IS NULL) AS contributions_not_calculated
         FROM finance_charges c LEFT JOIN finance_title_links l ON l.firm_id=c.firm_id AND l.title_id=c.title_id
         WHERE c.firm_id={firm_id} ORDER BY c.created_at DESC,c.id DESC LIMIT 200"
    )
    .select_as::<StoredCharge>()
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(Charge {
                id: row.id,
                title_id: row.title_id,
                legal_case_id: row.legal_case_id,
                kind: row.kind,
                amount_cents: row.amount_cents.to_string(),
                due_on: row.due_on,
                status: row.status,
                generic_description: row.generic_description,
                payment_payload: row.payment_payload_encrypted.map(|value| value.as_str().to_owned()),
                payment_line: row.payment_line_encrypted.map(|value| value.as_str().to_owned()),
                contributions_not_calculated: row.contributions_not_calculated,
            })
        })
        .collect()
}

pub async fn cancel_charge<P: PaymentProvider>(
    firm_id: i64,
    charge_id: i64,
    _provider: &P,
    audit_user_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let row = tx.query("SELECT id,title_id,status FROM finance_charges WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(charge_id).select_one_as::<(i64,i64,String)>().await?.ok_or_else(|| laravel::abort(404))?;
        if !matches!(row.2.as_str(), "criando" | "aguardando_dados" | "pendente" | "confirmado" | "erro") {
            return validation_error("charge", "Esta cobrança não pode ser cancelada.");
        }
        transition_charge_status_tx(tx, firm_id, charge_id, "cancelamento_pendente", None, None).await?;
        tx.query("UPDATE finance_charges SET cancellation_attempts=0,cancellation_next_attempt_at=now(),cancellation_error_code=NULL,updated_at=now() WHERE firm_id=$1 AND id=$2")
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
            json!({"kind": "provider_cancel_requested"}),
        )
        .await
    })
    .await
}

pub async fn validate_connection<P: PaymentProvider>(
    firm_id: i64,
    connection_id: i64,
    provider: &P,
) -> laravel::Result<bool> {
    let connection = db::query!("SELECT id,public_id::text AS public_id,firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,provider_account_id,credential_version,status FROM payment_provider_connections WHERE firm_id={firm_id} AND id={connection_id} AND status='active'")
        .select_one_as::<Connection>().await?.ok_or_else(|| laravel::abort(404))?;
    let credentials = credentials(&connection)?;
    if !provider.validate(&credentials, &connection.environment).await? {
        return Ok(false);
    }
    let account_identity = provider.account_identity(&credentials).await?;
    db::query!("UPDATE payment_provider_connections SET provider_account_id={account_identity},updated_at=now() WHERE firm_id={firm_id} AND id={connection_id}")
        .update().await?;
    Ok(true)
}

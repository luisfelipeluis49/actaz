use laravel::crypt;
use laravel::db::{self, Transaction};
use serde_json::json;

use super::{Connection, Credentials, audit, constant_time_token_eq, ensure_account, validation_error};
use crate::support::lenient_encrypted::LenientEncrypted;

const CONNECTIONS: &str = "payment_provider_connections";
const UNREADABLE_KEY: &str =
    "A chave guardada do provedor está ilegível. Um administrador precisa informar a chave de novo.";
const UNREADABLE_REVEAL: &str = "O token guardado está ilegível. Gere outro token.";

pub fn credentials(connection: &Connection) -> laravel::Result<Credentials> {
    let stored = connection
        .credentials_encrypted
        .read(CONNECTIONS, connection.id)
        .map_err(|_| laravel::abort_with(422, UNREADABLE_KEY))?;
    serde_json::from_str(stored.map(String::as_str).unwrap_or_default()).map_err(Into::into)
}

/// Whether a request that says it comes from the provider carries the token of the connection. A token that no key
/// opens proves nothing, so the request is refused.
pub(super) fn is_webhook_token(connection: &Connection, token: &str) -> bool {
    let expected = connection.webhook_token_encrypted.read(CONNECTIONS, connection.id);
    matches!(expected, Ok(Some(expected)) if constant_time_token_eq(expected, token))
}

pub async fn create_connection(
    firm_id: i64,
    provider: &str,
    environment: &str,
    mut credentials: Credentials,
    account_id: i64,
    created_by: i64,
    audit_user_id: i64,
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
    let (id, reveal_id) = db::transaction(async |tx| {
        ensure_account(tx, firm_id, account_id).await?;
        let id = tx.query("INSERT INTO payment_provider_connections(firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,created_by) VALUES($1,$2,$3,$4,$5,$6,$7) RETURNING id")
            .bind(firm_id).bind(provider).bind(environment).bind(credentials).bind(token_encrypted).bind(account_id).bind(created_by)
            .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
        audit(tx, firm_id, audit_user_id, "finance.payment_connection.created", "PaymentProviderConnection", id, json!({"kind": provider})).await?;
        let reveal_id = store_secret_reveal_tx(tx, firm_id, id, audit_user_id, &webhook_token).await?;
        Ok((id, reveal_id))
    }).await
        ?;
    Ok((id, reveal_id))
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

pub async fn ensure_settlement_account_exists(firm_id: i64, account_id: i64) -> laravel::Result<()> {
    let account = db::query!("SELECT kind,active FROM finance_accounts WHERE firm_id={firm_id} AND id={account_id}")
        .select_one_as::<(String, bool)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if account.0 != "banco" || !account.1 {
        return validation_error(
            "settlement_account_id",
            "Selecione uma conta bancária ativa para os recebimentos.",
        );
    }
    Ok(())
}

/// A key from another provider account needs every charge finished, and revokes the boleto release.
async fn release_boleto_for_new_account_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    connection_id: i64,
) -> laravel::Result<()> {
    let has_nonfinal = tx.query("SELECT EXISTS(SELECT 1 FROM finance_charges WHERE firm_id=$1 AND connection_id=$2 AND status NOT IN ('recebido','pago_simulado','cancelado','pago_apos_cancelamento','refundado'))")
        .bind(firm_id).bind(connection_id).scalar::<bool>().await?.unwrap_or(false);
    if has_nonfinal {
        return validation_error(
            "api_key",
            "A nova chave pertence a outra conta e há cobranças ainda não finalizadas.",
        );
    }
    tx.query("UPDATE firms SET boleto_liberado=FALSE,boleto_confirmed_on=NULL,boleto_confirmation_reference=NULL,boleto_settings_verified_on=NULL,boleto_settings_reference=NULL,boleto_dashboard_verified_on=NULL,boleto_dashboard_reference=NULL,boleto_serasa_verified_on=NULL,boleto_serasa_reference=NULL WHERE id=$1")
        .bind(firm_id).update().await?;
    Ok(())
}

pub async fn rotate_connection_credentials(
    firm_id: i64,
    connection_id: i64,
    mut credentials: Credentials,
    provider_account_id: &str,
    user_id: i64,
) -> laravel::Result<String> {
    let connection = db::query!("SELECT id,public_id::text AS public_id,firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,provider_account_id,credential_version,status FROM payment_provider_connections WHERE firm_id={firm_id} AND id={connection_id}")
        .select_one_as::<Connection>().await?.ok_or_else(|| laravel::abort(404))?;
    if connection.provider != "asaas" {
        return validation_error("provider", "A integração Efí estará disponível em breve.");
    }
    credentials.environment = connection.environment.clone();
    let encrypted_credentials = crypt::encrypt_string(&serde_json::to_string(&credentials)?)?;
    let token = uuid::Uuid::new_v4().to_string();
    let encrypted_token = crypt::encrypt_string(&token)?;
    let reveal_id = db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        let old_identity = tx.query("SELECT provider_account_id FROM payment_provider_connections WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(connection_id).scalar::<Option<String>>().await?.flatten().ok_or_else(|| laravel::abort(404))?;
        let account_changed = old_identity != provider_account_id;
        if account_changed {
            release_boleto_for_new_account_tx(tx, firm_id, connection_id).await?;
        }
        tx.query("UPDATE payment_provider_connections SET credentials_encrypted=$1,webhook_token_encrypted=$2,provider_account_id=$3,credential_version=credential_version+1,status='active',credentials_updated_at=now(),updated_at=now() WHERE firm_id=$4 AND id=$5")
            .bind(encrypted_credentials).bind(encrypted_token).bind(provider_account_id).bind(firm_id).bind(connection_id).update().await?;
        audit(tx, firm_id, user_id, "finance.payment_connection.rotated", "PaymentProviderConnection", connection_id, json!({"provider": "asaas", "account_changed": account_changed})).await?;
        store_secret_reveal_tx(tx, firm_id, connection_id, user_id, &token).await
    }).await?;
    Ok(reveal_id)
}

pub async fn regenerate_webhook_token(firm_id: i64, connection_id: i64, user_id: i64) -> laravel::Result<String> {
    let token = uuid::Uuid::new_v4().to_string();
    let encrypted_token = crypt::encrypt_string(&token)?;
    db::transaction(async |tx| {
        tx.query("SELECT id FROM payment_provider_connections WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id)
            .bind(connection_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        tx.query("UPDATE payment_provider_connections SET webhook_token_encrypted=$1,updated_at=now() WHERE firm_id=$2 AND id=$3")
            .bind(encrypted_token)
            .bind(firm_id)
            .bind(connection_id)
            .update()
            .await?;
        audit(
            tx,
            firm_id,
            user_id,
            "finance.payment_connection.token_regenerated",
            "PaymentProviderConnection",
            connection_id,
            json!({"kind": "webhook_token"}),
        )
        .await?;
        store_secret_reveal_tx(tx, firm_id, connection_id, user_id, &token).await
    })
    .await
}

async fn store_secret_reveal_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    connection_id: i64,
    actor_user_id: i64,
    secret: &str,
) -> laravel::Result<String> {
    let id = uuid::Uuid::new_v4().to_string();
    let encrypted = crypt::encrypt_string(secret)?;
    tx.query("INSERT INTO payment_secret_reveals(id,firm_id,connection_id,actor_user_id,secret_encrypted) VALUES($1::uuid,$2,$3,$4,$5)")
        .bind(id.as_str())
        .bind(firm_id)
        .bind(connection_id)
        .bind(actor_user_id)
        .bind(encrypted.as_str())
        .insert()
        .await?;
    Ok(id)
}

pub async fn consume_secret_reveal(
    firm_id: i64,
    actor_user_id: i64,
    reveal_id: &str,
) -> laravel::Result<(String, String)> {
    uuid::Uuid::parse_str(reveal_id).map_err(|_| laravel::abort(404))?;
    db::transaction(async |tx| {
        let row = tx.query("UPDATE payment_secret_reveals r SET consumed_at=now() FROM payment_provider_connections p WHERE r.firm_id=$1 AND r.id=$2::uuid AND r.actor_user_id=$3 AND r.consumed_at IS NULL AND r.expires_at>now() AND p.firm_id=r.firm_id AND p.id=r.connection_id RETURNING r.secret_encrypted,p.public_id::text")
            .bind(firm_id)
            .bind(reveal_id)
            .bind(actor_user_id)
            .select_one_as::<(LenientEncrypted<String>,String)>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let (secret, public_id) = row;
        if secret.is_unreadable() {
            return Err(laravel::abort_with(422, UNREADABLE_REVEAL));
        }
        let secret = secret.read("payment_secret_reveals", 0).ok().flatten().cloned();
        Ok((secret.ok_or_else(|| laravel::abort(404))?, public_id))
    })
    .await
}

pub async fn disconnect_connection(firm_id: i64, connection_id: i64, user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SELECT id FROM payment_provider_connections WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id)
            .bind(connection_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        tx.query(
            "UPDATE payment_provider_connections SET status='disconnected',updated_at=now() WHERE firm_id=$1 AND id=$2",
        )
        .bind(firm_id)
        .bind(connection_id)
        .update()
        .await?;
        audit(
            tx,
            firm_id,
            user_id,
            "finance.payment_connection.disconnected",
            "PaymentProviderConnection",
            connection_id,
            json!({}),
        )
        .await
    })
    .await
}

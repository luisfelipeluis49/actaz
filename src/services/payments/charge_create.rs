use laravel::crypt;
use laravel::db::{self, Transaction};

use super::charge_prepare::{ChargeRequest, Prepared, prepare_charge_tx};
use super::{
    PaymentProvider, ProviderCharge, lock_firm_share_tx, map_charge_status, transition_charge_status_tx,
    validation_error,
};

pub async fn create_charge<P: PaymentProvider>(
    firm_id: i64,
    title_id: i64,
    kind: &str,
    amount_cents: Option<i64>,
    due_on: &str,
    provider: &P,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    if !matches!(kind, "boleto" | "pix") {
        return validation_error("kind", "Selecione boleto ou PIX.");
    }
    let request = ChargeRequest {
        firm_id,
        title_id,
        kind,
        amount_cents,
        due_on,
        audit_user_id,
    };
    let prepared = db::transaction(async |tx| prepare_charge_tx(tx, &request).await).await?;
    let charge_id = prepared.charge_id;
    if prepared.is_settling() {
        return Ok(charge_id);
    }
    let Some(result) = obtain_provider_charge(firm_id, &prepared, provider).await? else {
        return Ok(charge_id);
    };
    verify_provider_result(firm_id, &prepared, &result).await?;
    // Save the remote ID before retryable instruction retrieval; the credential version guards in-flight rotations.
    let creation_status = if result.status == "RECEIVED" {
        "confirmado"
    } else {
        map_charge_status(&result.status)
    };
    record_remote_id(firm_id, &prepared, &result, provider).await?;
    store_instructions(firm_id, &prepared, &result, creation_status, provider).await?;
    Ok(charge_id)
}

/// Reads the provider charge, or finds/creates it under a creation lease.
/// `None` means another worker owns the creation or it must not be created now.
async fn obtain_provider_charge<P: PaymentProvider>(
    firm_id: i64,
    prepared: &Prepared,
    provider: &P,
) -> laravel::Result<Option<ProviderCharge>> {
    let (charge_id, credentials) = (prepared.charge_id, &prepared.credentials);
    if let Some(provider_charge_id) = prepared.provider_charge_id.as_deref() {
        return provider.get_charge(credentials, provider_charge_id).await.map(Some);
    }
    if !claim_creation_lease(firm_id, prepared).await? {
        return Ok(None);
    }
    match provider
        .find_charge_by_reference(credentials, &prepared.external_reference)
        .await
    {
        Ok(Some(found)) => return Ok(Some(found)),
        Ok(None) => {}
        Err(error) => {
            set_charge_failed(firm_id, charge_id, "provider_lookup_error").await?;
            return Err(error);
        }
    }
    if !prepared.is_creatable() {
        db::query!(
            "UPDATE finance_charges SET provider_creation_lease_until=NULL WHERE firm_id={firm_id} AND id={charge_id}"
        )
        .update()
        .await?;
        return Ok(None);
    }
    match provider.create_charge(credentials, &prepared.input).await {
        Ok(created) => Ok(Some(created)),
        Err(error) => {
            set_charge_failed(firm_id, charge_id, "provider_error").await?;
            Err(error)
        }
    }
}

async fn claim_creation_lease(firm_id: i64, prepared: &Prepared) -> laravel::Result<bool> {
    let (credential_version, charge_id) = (prepared.connection.credential_version, prepared.charge_id);
    let claimed = db::transaction(async |tx| {
        tx.query("UPDATE finance_charges SET provider_creation_lease_until=now()+interval '10 minutes',credential_version_snapshot=$1,updated_at=now() WHERE firm_id=$2 AND id=$3 AND provider_charge_id IS NULL AND status NOT IN ('recebido','pago_simulado','cancelado','pago_apos_cancelamento','refundado') AND (provider_creation_lease_until IS NULL OR provider_creation_lease_until<=now()) RETURNING id")
            .bind(credential_version).bind(firm_id).bind(charge_id).select_one_as::<(i64,)>().await
    }).await?;
    Ok(claimed.is_some())
}

async fn verify_provider_result(firm_id: i64, prepared: &Prepared, result: &ProviderCharge) -> laravel::Result<()> {
    let mismatch = result.id.is_empty()
        || result.amount_cents != prepared.input.amount_cents
        || result.currency != "BRL"
        || result
            .external_reference
            .as_deref()
            .is_some_and(|value| value != prepared.external_reference);
    if !mismatch {
        return Ok(());
    }
    set_charge_failed(firm_id, prepared.charge_id, "provider_mismatch").await?;
    validation_error(
        "charge",
        "O provedor retornou dados incompatíveis com a cobrança solicitada.",
    )
}

/// Stores the remote id as `aguardando_dados` before the retryable instruction fetch.
async fn record_remote_id<P: PaymentProvider>(
    firm_id: i64,
    prepared: &Prepared,
    result: &ProviderCharge,
    provider: &P,
) -> laravel::Result<()> {
    let charge_id = prepared.charge_id;
    if prepared.provider_charge_id.is_none() {
        if persist_provider_charge_id(firm_id, prepared, result, "aguardando_dados", provider).await? {
            return Ok(());
        }
        return validation_error(
            "api_key",
            "A chave do provedor mudou durante a criação; a cobrança foi cancelada.",
        );
    }
    db::transaction(async |tx| {
        transition_charge_status_tx(tx, firm_id, charge_id, "aguardando_dados", Some(&result.id), None).await?;
        Ok(())
    })
    .await
}

/// Fetches and encrypts the payment instructions, then moves the charge to its creation status.
async fn store_instructions<P: PaymentProvider>(
    firm_id: i64,
    prepared: &Prepared,
    result: &ProviderCharge,
    creation_status: &str,
    provider: &P,
) -> laravel::Result<()> {
    let (charge_id, kind) = (prepared.charge_id, prepared.input.kind.as_str());
    let (payment_payload, payment_line) = provider
        .payment_instructions(&prepared.credentials, &result.id, kind)
        .await?;
    if (kind == "pix" && payment_payload.is_none()) || (kind == "boleto" && payment_line.is_none()) {
        return Err(laravel::abort(502));
    }
    let encrypted_payload = payment_payload.as_deref().map(crypt::encrypt_string).transpose()?;
    let encrypted_line = payment_line.as_deref().map(crypt::encrypt_string).transpose()?;
    db::transaction(async |tx| {
        let next_status = transition_charge_status_tx(tx, firm_id, charge_id, creation_status, Some(&result.id), None).await?;
        tx.query("UPDATE finance_charges SET status=$1,payment_payload_encrypted=$2,payment_line_encrypted=$3,updated_at=now() WHERE firm_id=$4 AND id=$5")
            .bind(next_status).bind(encrypted_payload.as_deref()).bind(encrypted_line.as_deref()).bind(firm_id).bind(charge_id).update().await?;
        Ok(())
    }).await?;
    Ok(())
}

/// The connection's current credential version and the version the charge was created with.
async fn credential_versions_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    connection_id: i64,
    charge_id: i64,
) -> laravel::Result<(i64, i64)> {
    let current_version = tx
        .query("SELECT credential_version FROM payment_provider_connections WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(connection_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let charge_version = tx
        .query("SELECT credential_version_snapshot FROM finance_charges WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(charge_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok((current_version, charge_version))
}

async fn persist_provider_charge_id<P: PaymentProvider>(
    firm_id: i64,
    prepared: &Prepared,
    provider_charge: &ProviderCharge,
    proposed_status: &str,
    provider: &P,
) -> laravel::Result<bool> {
    let (connection_id, charge_id) = (prepared.connection.id, prepared.charge_id);
    let credential_version = prepared.connection.credential_version;
    let version_matches = db::transaction(async |tx| {
        lock_firm_share_tx(tx, firm_id).await?;
        let (current_version, charge_version) = credential_versions_tx(tx, firm_id, connection_id, charge_id).await?;
        let version_matches = current_version == credential_version && charge_version == credential_version;
        let proposed = if version_matches { proposed_status } else { "erro" };
        transition_charge_status_tx(
            tx,
            firm_id,
            charge_id,
            proposed,
            Some(&provider_charge.id),
            (!version_matches).then_some("credentials_rotated_during_creation"),
        )
        .await?;
        tx.query("UPDATE finance_charges SET provider_creation_lease_until=NULL,credential_version_snapshot=CASE WHEN $1 THEN $2 ELSE credential_version_snapshot END WHERE firm_id=$3 AND id=$4")
            .bind(version_matches)
            .bind(credential_version)
            .bind(firm_id)
            .bind(charge_id)
            .update()
            .await?;
        Ok(version_matches)
    })
    .await?;
    if !version_matches {
        let _ = provider.cancel_charge(&prepared.credentials, &provider_charge.id).await;
    }
    Ok(version_matches)
}

async fn set_charge_failed(firm_id: i64, charge_id: i64, error_code: &str) -> laravel::Result<()> {
    db::transaction(async |tx| {
        transition_charge_status_tx(tx, firm_id, charge_id, "erro", None, Some(error_code)).await?;
        tx.query("UPDATE finance_charges SET provider_creation_lease_until=NULL WHERE firm_id=$1 AND id=$2")
            .bind(firm_id)
            .bind(charge_id)
            .update()
            .await?;
        Ok(())
    })
    .await?;
    Ok(())
}

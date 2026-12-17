use laravel::crypt::{self, Encrypted};
use laravel::db::{self, FromRow};
use serde::Serialize;
use serde_json::json;

use super::{
    Credentials, NewCharge, Payer, PaymentProvider, ProviderCharge, audit, credentials, map_charge_status,
    transition_charge_status_tx, validation_error,
};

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
}

pub async fn connection(firm_id: i64) -> laravel::Result<Option<Connection>> {
    db::query!("SELECT id, public_id::text AS public_id, firm_id, provider, environment, credentials_encrypted, webhook_token_encrypted, settlement_account_id, provider_account_id, credential_version, status FROM payment_provider_connections WHERE firm_id={firm_id} AND status='active'")
        .select_one_as::<Connection>().await
}

pub async fn charges(firm_id: i64) -> laravel::Result<Vec<Charge>> {
    let rows = db::query!("SELECT c.id,c.title_id,l.legal_case_id,c.kind,c.amount_cents,c.due_on::text AS due_on,c.status,c.generic_description,c.payment_payload_encrypted,c.payment_line_encrypted FROM finance_charges c LEFT JOIN finance_title_links l ON l.firm_id=c.firm_id AND l.title_id=c.title_id WHERE c.firm_id={firm_id} ORDER BY c.created_at DESC,c.id DESC LIMIT 200")
        .select_as::<StoredCharge>().await?;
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
            })
        })
        .collect()
}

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
    let (connection, credentials, charge_id, external_reference, provider_charge_id, status, cancellation_error, input) = db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        let connection = tx.query("SELECT id,public_id::text AS public_id,firm_id,provider,environment,credentials_encrypted,webhook_token_encrypted,settlement_account_id,provider_account_id,credential_version,status FROM payment_provider_connections WHERE firm_id=$1 AND status='active' FOR SHARE")
            .bind(firm_id).select_one_as::<Connection>().await?.ok_or_else(|| laravel::abort(404))?;
        let credentials = credentials(&connection)?;
        let title = tx.query("SELECT t.amount_cents,t.status,t.kind,t.due_on::text,t.competence_month::text,l.contact_id,c.name,c.contact_type FROM finance_titles t LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id LEFT JOIN contacts c ON c.firm_id=l.firm_id AND c.id=l.contact_id WHERE t.firm_id=$1 AND t.id=$2 FOR UPDATE OF t")
            .bind(firm_id).bind(title_id).select_one_as::<(i64,String,String,String,String,Option<i64>,Option<String>,Option<String>)>().await?.ok_or_else(|| laravel::abort(404))?;
        if title.2 != "receber" || !matches!(title.1.as_str(), "aberto" | "parcial") {
            return validation_error("title_id", "A cobrança só pode ser criada para um título a receber em aberto ou parcial.");
        }
        if kind == "boleto" && connection.environment == "producao" {
            let released = tx.query("SELECT boleto_liberado FROM firms WHERE id=$1").bind(firm_id).scalar::<bool>().await?.unwrap_or(false);
            if !released { return validation_error("kind", "Boleto em produção bloqueado: registre a confirmação escrita do provedor conforme a regra 15 e o ADR 0034."); }
        }
        let Some(contact_id) = title.5 else { return validation_error("title_id", "Este título precisa estar vinculado a um contato cliente."); };
        let Some(name) = title.6 else { return Err(laravel::abort(404)); };
        if title.7.as_deref() != Some("client") {
            return validation_error("title_id", "Vincule o título a um contato cliente antes de gerar a cobrança.");
        }
        let document = tx.query("SELECT document_kind,document_encrypted FROM finance_contact_documents WHERE firm_id=$1 AND contact_id=$2")
            .bind(firm_id).bind(contact_id).select_one_as::<(String,Encrypted<String>)>().await?;
        let Some((_, document)) = document else { return validation_error("document", "Complete o CPF ou CNPJ do contato antes de gerar a cobrança."); };
        let paid = tx.query("SELECT COALESCE(sum(principal_cents),0)::bigint FROM finance_title_settlements WHERE firm_id=$1 AND title_id=$2 AND reversed_by_entry_id IS NULL")
            .bind(firm_id).bind(title_id).scalar::<i64>().await?.unwrap_or(0);
        let remaining = title.0.checked_sub(paid).filter(|value| *value > 0).ok_or_else(|| laravel::abort(422))?;
        let amount_cents = amount_cents.unwrap_or(remaining);
        if amount_cents <= 0 || amount_cents > remaining { return validation_error("amount_brl", "O valor deve ser positivo e não pode exceder o saldo do título."); }
        let description = format!("Honorários advocatícios — Título nº {title_id} — Ref. {}/{}", &title.4[5..7], &title.4[0..4]);
        let title_snapshot = tx.query("SELECT multa_bps,encargos_mode,contratual_monthly_bps FROM finance_title_charges WHERE firm_id=$1 AND title_id=$2")
            .bind(firm_id).bind(title_id).select_one_as::<(i32,String,Option<i32>)>().await?;
        let (multa_bps, encargos_mode, monthly_bps) = title_snapshot.unwrap_or((0, "legal".to_owned(), None));
        let interest_monthly_bps = if encargos_mode == "contratual" { monthly_bps.unwrap_or(0) } else { 0 };
        let existing = tx.query("SELECT id,external_reference,provider_charge_id,status,kind,amount_cents,due_on::text,payer_name_encrypted,payer_document_encrypted,multa_bps_snapshot,encargos_mode_snapshot,interest_monthly_bps_snapshot,cancellation_error_code FROM finance_charges WHERE firm_id=$1 AND connection_id=$2 AND title_id=$3 AND status IN ('criando','aguardando_dados','pendente','confirmado','cancelamento_pendente','requer_conciliacao','erro') ORDER BY id DESC LIMIT 1 FOR UPDATE")
            .bind(firm_id).bind(connection.id).bind(title_id)
            .select_one_as::<(i64,Option<String>,Option<String>,String,String,i64,String,Option<Encrypted<String>>,Option<Encrypted<String>>,i32,String,i32,Option<String>)>().await?;
        let (charge_id, provider_charge_id, external_reference, saved_status, cancellation_error, payer, multa_bps, interest_monthly_bps) = if let Some((id, saved_reference, provider_id, saved_status, saved_kind, saved_amount, saved_due, saved_name, saved_document, saved_multa_bps, _saved_mode, saved_interest_bps, cancellation_error)) = existing {
            if saved_status == "erro" && provider_id.is_some() {
                return validation_error("title_id", "Esta cobrança exige revisão administrativa antes de uma nova tentativa.");
            }
            if saved_kind != kind || saved_amount != amount_cents || saved_due != due_on {
                return validation_error("title_id", "Já existe uma tentativa de cobrança com outros dados para este título.");
            }
            let external_reference = saved_reference.unwrap_or_else(|| format!("actaz-finance-charge-{id}"));
            let name = saved_name.map(|value| value.as_str().to_owned()).unwrap_or(name);
            let document = saved_document.map(|value| value.as_str().to_owned()).unwrap_or_else(|| document.as_str().to_owned());
            (id, provider_id, external_reference, saved_status, cancellation_error, Payer { name, document }, saved_multa_bps, saved_interest_bps)
        } else {
            let name_encrypted = crypt::encrypt_string(&name)?;
            let document_encrypted = crypt::encrypt_string(document.as_str())?;
            let charge_id = tx.query("INSERT INTO finance_charges(firm_id,connection_id,title_id,provider,kind,amount_cents,due_on,status,payment_payload_encrypted,generic_description,contact_id,payer_name_encrypted,payer_document_encrypted,multa_bps_snapshot,encargos_mode_snapshot,interest_monthly_bps_snapshot,credential_version_snapshot) VALUES($1,$2,$3,$4,$5,$6,$7::date,'criando',NULL,$8,$9,$10,$11,$12,$13,$14,$15) RETURNING id")
                .bind(firm_id).bind(connection.id).bind(title_id).bind(connection.provider.as_str()).bind(kind).bind(amount_cents).bind(due_on).bind(description.as_str()).bind(contact_id).bind(name_encrypted.as_str()).bind(document_encrypted.as_str()).bind(multa_bps).bind(encargos_mode.as_str()).bind(interest_monthly_bps).bind(connection.credential_version)
                .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
            let external_reference = format!("actaz-finance-charge-{charge_id}");
            tx.query("UPDATE finance_charges SET external_reference=$1 WHERE firm_id=$2 AND id=$3")
                .bind(external_reference.as_str()).bind(firm_id).bind(charge_id).update().await?;
            audit(tx, firm_id, audit_user_id, "finance.charge.created", "FinanceCharge", charge_id, json!({"kind": kind})).await?;
            (charge_id, None, external_reference, "criando".to_owned(), None, Payer { name, document: document.as_str().to_owned() }, multa_bps, interest_monthly_bps)
        };
        let saved_name = crypt::encrypt_string(&payer.name)?;
        let saved_document = crypt::encrypt_string(&payer.document)?;
        tx.query("UPDATE finance_charges SET external_reference=COALESCE(external_reference,$1),contact_id=$2,payer_name_encrypted=COALESCE(payer_name_encrypted,$3),payer_document_encrypted=COALESCE(payer_document_encrypted,$4) WHERE firm_id=$5 AND id=$6")
            .bind(external_reference.as_str()).bind(contact_id).bind(saved_name.as_str()).bind(saved_document.as_str()).bind(firm_id).bind(charge_id).update().await?;
        let provider_input = NewCharge {
            local_charge_id: charge_id, external_reference: external_reference.clone(), title_id, amount_cents,
            due_on: due_on.to_owned(), kind: kind.to_owned(), description,
            multa_bps, interest_monthly_bps,
            payer,
        };
        Ok((connection, credentials, charge_id, external_reference, provider_charge_id, saved_status, cancellation_error, provider_input))
    }).await?;

    if matches!(status.as_str(), "cancelamento_pendente" | "requer_conciliacao") && provider_charge_id.is_some() {
        return Ok(charge_id);
    }
    let result = if let Some(provider_charge_id) = provider_charge_id.as_deref() {
        provider.get_charge(&credentials, provider_charge_id).await?
    } else {
        let claimed = db::transaction(async |tx| {
            tx.query("UPDATE finance_charges SET provider_creation_lease_until=now()+interval '10 minutes',credential_version_snapshot=$1,updated_at=now() WHERE firm_id=$2 AND id=$3 AND provider_charge_id IS NULL AND status NOT IN ('recebido','pago_simulado','cancelado','pago_apos_cancelamento','refundado') AND (provider_creation_lease_until IS NULL OR provider_creation_lease_until<=now()) RETURNING id")
                .bind(connection.credential_version).bind(firm_id).bind(charge_id).select_one_as::<(i64,)>().await
        }).await?.is_some();
        if !claimed {
            return Ok(charge_id);
        }
        let found = match provider
            .find_charge_by_reference(&credentials, &external_reference)
            .await
        {
            Ok(found) => found,
            Err(error) => {
                set_charge_failed(firm_id, charge_id, "provider_lookup_error").await?;
                return Err(error);
            }
        };
        match found {
            Some(found) => found,
            None => {
                if !matches!(
                    status.as_str(),
                    "criando" | "aguardando_dados" | "pendente" | "confirmado" | "erro"
                ) || cancellation_error.is_some()
                {
                    db::query!("UPDATE finance_charges SET provider_creation_lease_until=NULL WHERE firm_id={firm_id} AND id={charge_id}")
                        .update().await?;
                    return Ok(charge_id);
                }
                match provider.create_charge(&credentials, &input).await {
                    Ok(created) => created,
                    Err(error) => {
                        set_charge_failed(firm_id, charge_id, "provider_error").await?;
                        return Err(error);
                    }
                }
            }
        }
    };
    if result.id.is_empty()
        || result.amount_cents != input.amount_cents
        || result.currency != "BRL"
        || result
            .external_reference
            .as_deref()
            .is_some_and(|value| value != external_reference)
    {
        set_charge_failed(firm_id, charge_id, "provider_mismatch").await?;
        return validation_error(
            "charge",
            "O provedor retornou dados incompatíveis com a cobrança solicitada.",
        );
    }
    // Save the remote ID before retryable instruction retrieval; the credential version guards in-flight rotations.
    let creation_status = if result.status == "RECEIVED" {
        "confirmado"
    } else {
        map_charge_status(&result.status)
    };
    let instruction_status = "aguardando_dados";
    if provider_charge_id.is_none()
        && !persist_provider_charge_id(
            firm_id,
            connection.id,
            charge_id,
            connection.credential_version,
            &result,
            instruction_status,
            provider,
            &credentials,
        )
        .await?
    {
        return validation_error(
            "api_key",
            "A chave do provedor mudou durante a criação; a cobrança foi cancelada.",
        );
    }
    if provider_charge_id.is_some() {
        db::transaction(async |tx| {
            transition_charge_status_tx(tx, firm_id, charge_id, instruction_status, Some(&result.id), None).await?;
            Ok(())
        })
        .await?;
    }
    let (payment_payload, payment_line) = provider
        .payment_instructions(&credentials, &result.id, &input.kind)
        .await?;
    if (input.kind == "pix" && payment_payload.is_none()) || (input.kind == "boleto" && payment_line.is_none()) {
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
    Ok(charge_id)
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

#[allow(clippy::too_many_arguments)]
async fn persist_provider_charge_id<P: PaymentProvider>(
    firm_id: i64,
    connection_id: i64,
    charge_id: i64,
    credential_version: i64,
    provider_charge: &ProviderCharge,
    proposed_status: &str,
    provider: &P,
    credentials: &Credentials,
) -> laravel::Result<bool> {
    let version_matches = db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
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
        let version_matches = current_version == credential_version && charge_version == credential_version;
        let proposed = if version_matches {
            proposed_status
        } else {
            "erro"
        };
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
        let _ = provider.cancel_charge(credentials, &provider_charge.id).await;
    }
    Ok(version_matches)
}

async fn set_charge_failed(firm_id: i64, charge_id: i64, _error_code: &str) -> laravel::Result<()> {
    let error_code = _error_code;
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

use laravel::db::{self, Transaction};

use crate::support::key_rotation::{rewrap, rotate_column};

pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let mut count = rotate_connections_tx(tx).await?;
        count += rotate_contact_documents_tx(tx).await?;
        count += rotate_charges_tx(tx).await?;
        count += rotate_inbox_tx(tx).await?;
        count += rotate_secret_reveals_tx(tx).await?;
        Ok(count)
    })
    .await
}

async fn rotate_connections_tx(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let connections = tx.query("SELECT id,firm_id,credentials_encrypted,webhook_token_encrypted FROM payment_provider_connections ORDER BY id FOR UPDATE")
        .select_as::<(i64,i64,String,String)>().await?;
    let mut count = 0;
    for (id, firm_id, credentials, token) in connections {
        let credentials_value = rewrap("payment_provider_connections", id, Some(&credentials))?;
        let token_value = rewrap("payment_provider_connections", id, Some(&token))?;
        if credentials_value.is_none() && token_value.is_none() {
            continue;
        }
        tx.query("UPDATE payment_provider_connections SET credentials_encrypted=COALESCE($1,credentials_encrypted),webhook_token_encrypted=COALESCE($2,webhook_token_encrypted) WHERE firm_id=$3 AND id=$4")
            .bind(credentials_value).bind(token_value).bind(firm_id).bind(id).update().await?;
        count += 1;
    }
    Ok(count)
}

async fn rotate_contact_documents_tx(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let documents = tx.query("SELECT firm_id,contact_id,document_encrypted,address_encrypted FROM finance_contact_documents ORDER BY firm_id,contact_id FOR UPDATE")
        .select_as::<(i64,i64,String,Option<String>)>().await?;
    let mut count = 0;
    for (firm_id, contact_id, document, address) in documents {
        let document = rewrap("finance_contact_documents", contact_id, Some(&document))?;
        let address = rewrap("finance_contact_documents", contact_id, address.as_deref())?;
        if document.is_none() && address.is_none() {
            continue;
        }
        tx.query("UPDATE finance_contact_documents SET document_encrypted=COALESCE($1,document_encrypted),address_encrypted=COALESCE($2,address_encrypted) WHERE firm_id=$3 AND contact_id=$4")
            .bind(document)
            .bind(address)
            .bind(firm_id)
            .bind(contact_id)
            .update()
            .await?;
        count += 1;
    }
    Ok(count)
}

async fn rotate_charges_tx(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let charges = tx.query("SELECT id,firm_id,payment_payload_encrypted,payment_line_encrypted,payer_name_encrypted,payer_document_encrypted FROM finance_charges ORDER BY id FOR UPDATE")
        .select_as::<(i64,i64,Option<String>,Option<String>,Option<String>,Option<String>)>().await?;
    let mut count = 0;
    for (id, firm_id, payload, line, payer_name, payer_document) in charges {
        let payload = rewrap("finance_charges", id, payload.as_deref())?;
        let line = rewrap("finance_charges", id, line.as_deref())?;
        let payer_name = rewrap("finance_charges", id, payer_name.as_deref())?;
        let payer_document = rewrap("finance_charges", id, payer_document.as_deref())?;
        if payload.is_none() && line.is_none() && payer_name.is_none() && payer_document.is_none() {
            continue;
        }
        tx.query("UPDATE finance_charges SET payment_payload_encrypted=COALESCE($1,payment_payload_encrypted),payment_line_encrypted=COALESCE($2,payment_line_encrypted),payer_name_encrypted=COALESCE($3,payer_name_encrypted),payer_document_encrypted=COALESCE($4,payer_document_encrypted) WHERE firm_id=$5 AND id=$6")
            .bind(payload).bind(line).bind(payer_name).bind(payer_document).bind(firm_id).bind(id).update().await?;
        count += 1;
    }
    Ok(count)
}

async fn rotate_inbox_tx(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    rotate_column(
        tx,
        "payment_webhook_inbox",
        "SELECT id,firm_id,payload_encrypted FROM payment_webhook_inbox ORDER BY id FOR UPDATE",
        "UPDATE payment_webhook_inbox SET payload_encrypted=$1 WHERE firm_id=$2 AND id=$3",
    )
    .await
}

async fn rotate_secret_reveals_tx(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let reveals = tx
        .query("SELECT id::text,secret_encrypted FROM payment_secret_reveals ORDER BY id FOR UPDATE")
        .select_as::<(String, String)>()
        .await?;
    let mut count = 0;
    for (id, secret) in reveals {
        let Some(secret) = rewrap("payment_secret_reveals", &id, Some(&secret))? else {
            continue;
        };
        tx.query("UPDATE payment_secret_reveals SET secret_encrypted=$1 WHERE id=$2::uuid")
            .bind(secret)
            .bind(id)
            .update()
            .await?;
        count += 1;
    }
    Ok(count)
}

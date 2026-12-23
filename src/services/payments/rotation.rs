use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};

/// Re-encrypts the value under the current key when it still uses the previous one.
fn rotated(value: Option<Encrypted<String>>) -> laravel::Result<Option<String>> {
    value
        .filter(Encrypted::uses_previous_key)
        .map(|value| crypt::encrypt_string(value.as_str()))
        .transpose()
}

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
        .select_as::<(i64,i64,Encrypted<String>,Encrypted<String>)>().await?;
    let mut count = 0;
    for (id, firm_id, credentials, token) in connections {
        let credentials_value = rotated(Some(credentials))?;
        let token_value = rotated(Some(token))?;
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
        .select_as::<(i64,i64,Encrypted<String>,Option<Encrypted<String>>)>().await?;
    let mut count = 0;
    for (firm_id, contact_id, document, address) in documents {
        let (document, address) = (rotated(Some(document))?, rotated(address)?);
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
        .select_as::<(i64,i64,Option<Encrypted<String>>,Option<Encrypted<String>>,Option<Encrypted<String>>,Option<Encrypted<String>>)>().await?;
    let mut count = 0;
    for (id, firm_id, payload, line, payer_name, payer_document) in charges {
        let payload = rotated(payload)?;
        let line = rotated(line)?;
        let payer_name = rotated(payer_name)?;
        let payer_document = rotated(payer_document)?;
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
    let inbox = tx
        .query("SELECT id,firm_id,payload_encrypted FROM payment_webhook_inbox ORDER BY id FOR UPDATE")
        .select_as::<(i64, i64, Encrypted<String>)>()
        .await?;
    let mut count = 0;
    for (id, firm_id, payload) in inbox {
        let Some(payload) = rotated(Some(payload))? else {
            continue;
        };
        tx.query("UPDATE payment_webhook_inbox SET payload_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(payload)
            .bind(firm_id)
            .bind(id)
            .update()
            .await?;
        count += 1;
    }
    Ok(count)
}

async fn rotate_secret_reveals_tx(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let reveals = tx
        .query("SELECT id::text,secret_encrypted FROM payment_secret_reveals ORDER BY id FOR UPDATE")
        .select_as::<(String, Encrypted<String>)>()
        .await?;
    let mut count = 0;
    for (id, secret) in reveals {
        let Some(secret) = rotated(Some(secret))? else { continue };
        tx.query("UPDATE payment_secret_reveals SET secret_encrypted=$1 WHERE id=$2::uuid")
            .bind(secret)
            .bind(id)
            .update()
            .await?;
        count += 1;
    }
    Ok(count)
}

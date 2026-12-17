use laravel::crypt::{self, Encrypted};
use laravel::db::{self};

pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let connections = tx.query("SELECT id,firm_id,credentials_encrypted,webhook_token_encrypted FROM payment_provider_connections ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>,Encrypted<String>)>().await?;
        let mut count = 0;
        for (id, firm_id, credentials, token) in connections {
            let credentials_value = if credentials.uses_previous_key() { Some(crypt::encrypt_string(credentials.as_str())?) } else { None };
            let token_value = if token.uses_previous_key() { Some(crypt::encrypt_string(token.as_str())?) } else { None };
            if credentials_value.is_some() || token_value.is_some() {
                tx.query("UPDATE payment_provider_connections SET credentials_encrypted=COALESCE($1,credentials_encrypted),webhook_token_encrypted=COALESCE($2,webhook_token_encrypted) WHERE firm_id=$3 AND id=$4")
                    .bind(credentials_value).bind(token_value).bind(firm_id).bind(id).update().await?;
                count += 1;
            }
        }
        let documents = tx.query("SELECT firm_id,contact_id,document_encrypted FROM finance_contact_documents ORDER BY firm_id,contact_id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (firm_id, contact_id, document) in documents {
            if document.uses_previous_key() {
                tx.query("UPDATE finance_contact_documents SET document_encrypted=$1 WHERE firm_id=$2 AND contact_id=$3")
                    .bind(crypt::encrypt_string(document.as_str())?).bind(firm_id).bind(contact_id).update().await?;
                count += 1;
            }
        }
        let charges = tx.query("SELECT id,firm_id,payment_payload_encrypted,payment_line_encrypted,payer_name_encrypted,payer_document_encrypted FROM finance_charges ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Option<Encrypted<String>>,Option<Encrypted<String>>,Option<Encrypted<String>>,Option<Encrypted<String>>)>().await?;
        for (id, firm_id, payload, line, payer_name, payer_document) in charges {
            let payload = payload.filter(Encrypted::uses_previous_key).map(|value| crypt::encrypt_string(value.as_str())).transpose()?;
            let line = line.filter(Encrypted::uses_previous_key).map(|value| crypt::encrypt_string(value.as_str())).transpose()?;
            let payer_name = payer_name.filter(Encrypted::uses_previous_key).map(|value| crypt::encrypt_string(value.as_str())).transpose()?;
            let payer_document = payer_document.filter(Encrypted::uses_previous_key).map(|value| crypt::encrypt_string(value.as_str())).transpose()?;
            if payload.is_some() || line.is_some() || payer_name.is_some() || payer_document.is_some() {
                tx.query("UPDATE finance_charges SET payment_payload_encrypted=COALESCE($1,payment_payload_encrypted),payment_line_encrypted=COALESCE($2,payment_line_encrypted),payer_name_encrypted=COALESCE($3,payer_name_encrypted),payer_document_encrypted=COALESCE($4,payer_document_encrypted) WHERE firm_id=$5 AND id=$6")
                    .bind(payload).bind(line).bind(payer_name).bind(payer_document).bind(firm_id).bind(id).update().await?;
                count += 1;
            }
        }
        let inbox = tx.query("SELECT id,firm_id,payload_encrypted FROM payment_webhook_inbox ORDER BY id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (id, firm_id, payload) in inbox {
            if payload.uses_previous_key() {
                tx.query("UPDATE payment_webhook_inbox SET payload_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(crypt::encrypt_string(payload.as_str())?).bind(firm_id).bind(id).update().await?;
                count += 1;
            }
        }
        let reveals = tx.query("SELECT id::text,secret_encrypted FROM payment_secret_reveals ORDER BY id FOR UPDATE")
            .select_as::<(String,Encrypted<String>)>().await?;
        for (id, secret) in reveals {
            if secret.uses_previous_key() {
                tx.query("UPDATE payment_secret_reveals SET secret_encrypted=$1 WHERE id=$2::uuid")
                    .bind(crypt::encrypt_string(secret.as_str())?).bind(id).update().await?;
                count += 1;
            }
        }
        Ok(count)
    }).await
}

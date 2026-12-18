use laravel::crypt::Encrypted;
use laravel::db::{self, Transaction, query};
use serde::Serialize;

use super::{ExportRow, SCRUBBED};

/// Member removal (ADR 0067 pattern): actor references become pseudonyms in the trail. Runs inside `with_erasure`.
pub async fn pseudonymize_member_in(firm_id: i64, user_id: i64, pseudonym: &str) -> laravel::Result<()> {
    query!(
        "UPDATE signature_requests SET created_by_user_id = NULL, updated_at = now()
            WHERE firm_id = {firm_id} AND created_by_user_id = {user_id}"
    )
    .update()
    .await?;
    query!(
        "UPDATE signature_requests SET sent_by_user_id = NULL, updated_at = now()
            WHERE firm_id = {firm_id} AND sent_by_user_id = {user_id}"
    )
    .update()
    .await?;
    query!(
        "UPDATE signature_requests SET cancelled_by_user_id = NULL, updated_at = now()
            WHERE firm_id = {firm_id} AND cancelled_by_user_id = {user_id}"
    )
    .update()
    .await?;
    query!(
        "UPDATE signature_events SET actor_user_id = NULL, actor_pseudonym = {pseudonym}
            WHERE firm_id = {firm_id} AND actor_user_id = {user_id}"
    )
    .update()
    .await?;
    Ok(())
}

/// Erasure of the Vault document: the request keeps its status and hash, and loses the link to the document.
pub async fn scrub_document_in(tx: &mut Transaction<'_>, firm_id: i64, document_id: i64) -> laravel::Result<()> {
    tx.query(
        "UPDATE signature_requests SET vault_document_id = NULL, updated_at = now()
            WHERE firm_id = $1 AND vault_document_id = $2",
    )
    .bind(firm_id)
    .bind(document_id)
    .update()
    .await?;
    Ok(())
}

/// Erasure of a contact: signer names and e-mails are scrubbed and the link is cut.
pub async fn scrub_contact_in(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let scrubbed = laravel::crypt::encrypt_string(SCRUBBED)?;
    tx.query(
        "UPDATE signature_signers SET name_encrypted = $3, email_encrypted = $3, contact_id = NULL, pii_scrubbed_at = COALESCE(pii_scrubbed_at, now())
            WHERE firm_id = $1 AND contact_id = $2",
    )
    .bind(firm_id)
    .bind(contact_id)
    .bind(scrubbed)
    .update()
    .await?;
    Ok(())
}

/// Contact merge: the signers of the source contact follow the target.
pub async fn merge_contact_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    source_id: i64,
    target_id: i64,
) -> laravel::Result<()> {
    tx.query("UPDATE signature_signers SET contact_id = $3 WHERE firm_id = $1 AND contact_id = $2")
        .bind(firm_id)
        .bind(source_id)
        .bind(target_id)
        .update()
        .await?;
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct ExportedSignature {
    pub request_status: String,
    pub signer_status: String,
    pub signed_at: Option<String>,
}

/// LGPD export (ADR 0064): the signature records that name this contact. Document content is never included.
pub async fn export_for_contact(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedSignature>> {
    let rows = query!(
        "SELECT request.status AS request_status, signer.status AS signer_status,
                to_char(signer.signed_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS signed_at
            FROM signature_signers AS signer
            JOIN signature_requests AS request ON request.firm_id = signer.firm_id AND request.id = signer.request_id
            WHERE signer.firm_id = {firm_id} AND signer.contact_id = {contact_id}
            ORDER BY request.id, signer.position"
    )
    .select_as::<ExportRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| ExportedSignature {
            request_status: row.request_status,
            signer_status: row.signer_status,
            signed_at: row.signed_at,
        })
        .collect())
}

/// `sealed:rotate-keys`: re-wraps signer names and e-mails sealed under the previous `APP_KEY` (ADR 0068).
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let mut changed = 0_u64;
        let rows = tx
            .query("SELECT firm_id, id, name_encrypted, email_encrypted FROM signature_signers ORDER BY firm_id, id FOR UPDATE")
            .select_as::<(i64, i64, Encrypted<String>, Encrypted<String>)>()
            .await?;
        for (firm_id, id, name, email) in rows {
            let name_new = if name.uses_previous_key() {
                Some(laravel::crypt::encrypt_string(name.as_str())?)
            } else {
                None
            };
            let email_new = if email.uses_previous_key() {
                Some(laravel::crypt::encrypt_string(email.as_str())?)
            } else {
                None
            };
            if name_new.is_none() && email_new.is_none() {
                continue;
            }
            changed += 1;
            tx.query(
                "UPDATE signature_signers
                    SET name_encrypted = COALESCE($3, name_encrypted), email_encrypted = COALESCE($4, email_encrypted)
                    WHERE firm_id = $1 AND id = $2",
            )
            .bind(firm_id)
            .bind(id)
            .bind(name_new)
            .bind(email_new)
            .update()
            .await?;
        }
        Ok(changed)
    })
    .await
}

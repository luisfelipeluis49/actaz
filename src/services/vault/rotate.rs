use laravel::db::{self, FromRow};

use super::envelope::{unwrap_data_key_with_key_id, wrap_data_key};

#[derive(FromRow)]
struct StoredKey {
    id: i64,
    firm_id: i64,
    data_key_encrypted: String,
}

#[derive(FromRow)]
struct StoredTranscript {
    id: i64,
    firm_id: i64,
    transcript_encrypted: Option<laravel::crypt::Encrypted<String>>,
}

/// Re-wraps Vault data keys and re-encrypts stored transcripts after APP_KEY rotation.
/// Titles and file contents use their data keys and remain unchanged.
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    Box::pin(db::transaction(async |tx| {
        let rows = tx
            .query("SELECT id,firm_id,data_key_encrypted FROM vault_documents WHERE erased_at IS NULL ORDER BY firm_id,id FOR UPDATE")
            .select_as::<StoredKey>()
            .await?;
        let mut rotated = 0;
        for row in rows {
            let (data_key, used_previous_key) =
                unwrap_data_key_with_key_id(row.firm_id, row.id, &row.data_key_encrypted)?;
            if used_previous_key {
                let wrapped = wrap_data_key(row.firm_id, row.id, &data_key)?;
                tx.query("UPDATE vault_documents SET data_key_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(wrapped)
                    .bind(row.firm_id)
                    .bind(row.id)
                    .update()
                    .await?;
                rotated += 1;
            }
        }
        let transcripts = tx
            .query(
                "SELECT id,firm_id,transcript_encrypted FROM vault_documents
                 WHERE erased_at IS NULL AND transcript_encrypted IS NOT NULL
                 ORDER BY firm_id,id FOR UPDATE",
            )
            .select_as::<StoredTranscript>()
            .await?;
        for row in transcripts {
            if let Some(value) = row.transcript_encrypted
                && value.uses_previous_key()
            {
                let rewrapped = laravel::crypt::encrypt_string(value.as_str())?;
                tx.query("UPDATE vault_documents SET transcript_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(rewrapped)
                    .bind(row.firm_id)
                    .bind(row.id)
                    .update()
                    .await?;
                rotated += 1;
            }
        }

        // Rotate new GED encrypted columns on vault_documents.
        #[derive(FromRow)]
        struct GedDocEncrypted {
            id: i64,
            firm_id: i64,
            digitized_by_name_encrypted: Option<laravel::crypt::Encrypted<String>>,
            digitization_process_encrypted: Option<laravel::crypt::Encrypted<String>>,
            legal_hold_reason_encrypted: Option<laravel::crypt::Encrypted<String>>,
        }
        let ged_docs = tx
            .query(
                "SELECT id, firm_id, digitized_by_name_encrypted, digitization_process_encrypted, legal_hold_reason_encrypted
                 FROM vault_documents
                 WHERE erased_at IS NULL
                   AND (digitized_by_name_encrypted IS NOT NULL
                        OR digitization_process_encrypted IS NOT NULL
                        OR legal_hold_reason_encrypted IS NOT NULL)
                 ORDER BY firm_id, id FOR UPDATE",
            )
            .select_as::<GedDocEncrypted>()
            .await?;
        for row in ged_docs {
            if let Some(v) = row.digitized_by_name_encrypted
                && v.uses_previous_key()
            {
                let rewrapped = laravel::crypt::encrypt_string(v.as_str())?;
                tx.query("UPDATE vault_documents SET digitized_by_name_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(rewrapped)
                    .bind(row.firm_id)
                    .bind(row.id)
                    .update()
                    .await?;
                rotated += 1;
            }
            if let Some(v) = row.digitization_process_encrypted
                && v.uses_previous_key()
            {
                let rewrapped = laravel::crypt::encrypt_string(v.as_str())?;
                tx.query("UPDATE vault_documents SET digitization_process_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(rewrapped)
                    .bind(row.firm_id)
                    .bind(row.id)
                    .update()
                    .await?;
                rotated += 1;
            }
            if let Some(v) = row.legal_hold_reason_encrypted
                && v.uses_previous_key()
            {
                let rewrapped = laravel::crypt::encrypt_string(v.as_str())?;
                tx.query("UPDATE vault_documents SET legal_hold_reason_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(rewrapped)
                    .bind(row.firm_id)
                    .bind(row.id)
                    .update()
                    .await?;
                rotated += 1;
            }
        }

        // Rotate immutable GED tables under transaction-local GUC with save/restore.
        let prev_rotation = tx
            .query("SELECT current_setting('actaz.vault_key_rotation', true)")
            .scalar::<Option<String>>()
            .await?
            .flatten()
            .unwrap_or_default();
        tx.query("SELECT set_config('actaz.vault_key_rotation', 'on', true)")
            .statement()
            .await?;

        #[derive(FromRow)]
        struct VersionRow {
            id: i64,
            firm_id: i64,
            document_id: i64,
            data_key_encrypted: String,
            change_note_encrypted: Option<laravel::crypt::Encrypted<String>>,
        }
        let versions = tx
            .query(
                "SELECT id, firm_id, document_id, data_key_encrypted, change_note_encrypted
                 FROM vault_document_versions
                 WHERE erased_at IS NULL
                 ORDER BY firm_id, id FOR UPDATE",
            )
            .select_as::<VersionRow>()
            .await?;
        for row in versions {
            let (data_key, used_prev) =
                unwrap_data_key_with_key_id(row.firm_id, row.document_id, &row.data_key_encrypted)?;
            if used_prev {
                let wrapped = wrap_data_key(row.firm_id, row.document_id, &data_key)?;
                tx.query(
                    "UPDATE vault_document_versions SET data_key_encrypted = $1 WHERE firm_id = $2 AND id = $3",
                )
                .bind(wrapped)
                .bind(row.firm_id)
                .bind(row.id)
                .update()
                .await?;
                rotated += 1;
            }
            if let Some(v) = row.change_note_encrypted
                && v.uses_previous_key()
            {
                let rewrapped = laravel::crypt::encrypt_string(v.as_str())?;
                tx.query(
                    "UPDATE vault_document_versions SET change_note_encrypted = $1 WHERE firm_id = $2 AND id = $3",
                )
                .bind(rewrapped)
                .bind(row.firm_id)
                .bind(row.id)
                .update()
                .await?;
                rotated += 1;
            }
        }

        #[derive(FromRow)]
        struct SingleEnc {
            id: i64,
            firm_id: i64,
            val: Option<laravel::crypt::Encrypted<String>>,
        }
        let lifecycle_reasons = tx
            .query(
                "SELECT id, firm_id, reason_encrypted AS val
                 FROM vault_document_lifecycle_logs
                 WHERE reason_encrypted IS NOT NULL
                 ORDER BY id FOR UPDATE",
            )
            .select_as::<SingleEnc>()
            .await?;
        for row in lifecycle_reasons {
            if let Some(v) = row.val
                && v.uses_previous_key()
            {
                let rewrapped = laravel::crypt::encrypt_string(v.as_str())?;
                tx.query("UPDATE vault_document_lifecycle_logs SET reason_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(rewrapped)
                    .bind(row.firm_id)
                    .bind(row.id)
                    .update()
                    .await?;
                rotated += 1;
            }
        }

        #[derive(FromRow)]
        struct DisposalReqEnc {
            id: i64,
            firm_id: i64,
            reason_encrypted: laravel::crypt::Encrypted<String>,
            decision_note_encrypted: Option<laravel::crypt::Encrypted<String>>,
        }
        let disposal_reqs = tx
            .query(
                "SELECT id, firm_id, reason_encrypted, decision_note_encrypted
                 FROM vault_disposal_requests
                 ORDER BY id FOR UPDATE",
            )
            .select_as::<DisposalReqEnc>()
            .await?;
        for row in disposal_reqs {
            if row.reason_encrypted.uses_previous_key() {
                let rewrapped = laravel::crypt::encrypt_string(row.reason_encrypted.as_str())?;
                tx.query(
                    "UPDATE vault_disposal_requests SET reason_encrypted = $1 WHERE firm_id = $2 AND id = $3",
                )
                .bind(rewrapped)
                .bind(row.firm_id)
                .bind(row.id)
                .update()
                .await?;
                rotated += 1;
            }
            if let Some(v) = row.decision_note_encrypted
                && v.uses_previous_key()
            {
                let rewrapped = laravel::crypt::encrypt_string(v.as_str())?;
                tx.query(
                    "UPDATE vault_disposal_requests SET decision_note_encrypted = $1 WHERE firm_id = $2 AND id = $3",
                )
                .bind(rewrapped)
                .bind(row.firm_id)
                .bind(row.id)
                .update()
                .await?;
                rotated += 1;
            }
        }

        let disposal_terms = tx
            .query(
                "SELECT id, firm_id, reason_encrypted AS val
                 FROM vault_disposal_terms
                 ORDER BY id FOR UPDATE",
            )
            .select_as::<SingleEnc>()
            .await?;
        for row in disposal_terms {
            if let Some(v) = row.val
                && v.uses_previous_key()
            {
                let rewrapped = laravel::crypt::encrypt_string(v.as_str())?;
                tx.query("UPDATE vault_disposal_terms SET reason_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(rewrapped)
                    .bind(row.firm_id)
                    .bind(row.id)
                    .update()
                    .await?;
                rotated += 1;
            }
        }

        tx.query("SELECT set_config('actaz.vault_key_rotation', $1, true)")
            .bind(prev_rotation)
            .statement()
            .await?;

        Ok(rotated)
    }))
    .await
}

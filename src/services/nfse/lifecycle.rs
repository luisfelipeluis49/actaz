//! Key rotation (`sealed:rotate-keys`), member removal, and invoice cancellation guards for NFS-e (#439, ADR 0086).

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};

use crate::services::certificates::{unwrap_dek_for_domain, wrap_dek_for_domain};
use crate::services::invoicing::field_error;

use super::custody::{FIRM_CERT_KEK_DOMAIN, PURPOSE_WRAPPED_DEK, firm_cert_aad};
use super::issuance_found_place::bare_number;
use super::issuance_history::substitute_missing_tx;
use super::issuance_locks::audit_document_tx;
use super::state_notes::CODE_NOTE_SEEN;

#[derive(db::FromRow)]
struct FirmCertRotationRow {
    id: i64,
    firm_id: i64,
    wrapped_dek: Option<String>,
}

#[derive(db::FromRow)]
struct NfseDocRotationRow {
    id: i64,
    firm_id: i64,
    taker_document_encrypted: Option<Encrypted<String>>,
    dps_xml_encrypted: Option<Encrypted<String>>,
    authorized_xml_encrypted: Option<Encrypted<String>>,
    cancellation_xml_encrypted: Option<Encrypted<String>>,
    cancellation_reason_encrypted: Option<Encrypted<String>>,
}

/// Rotates `firm_certificates.wrapped_dek` and all encrypted XML/reason columns on `nfse_documents`.
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let certs = rotate_firm_certificates_tx(tx).await?;
        let docs = rotate_nfse_documents_tx(tx).await?;
        Ok(certs + docs)
    })
    .await
}

/// The rows stay locked while the documents are rotated. `FOR UPDATE` would stop a claim that holds a document and
/// names its certificate, and that claim would hold the rotation (`issuance_locks`).
async fn rotate_firm_certificates_tx(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let mut after_id = 0_i64;
    let mut rotated = 0_u64;
    loop {
        let rows = tx
            .query(
                "SELECT id, firm_id, wrapped_dek FROM firm_certificates
                 WHERE id > $1 AND wrapped_dek IS NOT NULL
                 ORDER BY id LIMIT 100 FOR NO KEY UPDATE",
            )
            .bind(after_id)
            .select_as::<FirmCertRotationRow>()
            .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            after_id = row.id;
            if rotate_cert_row(tx, row).await? {
                rotated += 1;
            }
        }
    }
}

async fn rotate_cert_row(tx: &mut Transaction<'_>, row: FirmCertRotationRow) -> laravel::Result<bool> {
    let Some(wrapped) = row.wrapped_dek.as_deref() else {
        return Ok(false);
    };
    let bind = firm_cert_aad(row.firm_id, row.id, PURPOSE_WRAPPED_DEK);
    let (dek, used_previous) = unwrap_dek_for_domain(FIRM_CERT_KEK_DOMAIN, &bind, wrapped)?;
    if !used_previous {
        return Ok(false);
    }
    let rewrapped = wrap_dek_for_domain(FIRM_CERT_KEK_DOMAIN, &bind, &dek)?;
    tx.query("UPDATE firm_certificates SET wrapped_dek = $1, updated_at = NOW() WHERE firm_id = $2 AND id = $3")
        .bind(rewrapped)
        .bind(row.firm_id)
        .bind(row.id)
        .update()
        .await?;
    Ok(true)
}

async fn rotate_nfse_documents_tx(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let mut after_id = 0_i64;
    let mut rotated = 0_u64;
    loop {
        let rows = tx
            .query(
                "SELECT id, firm_id, taker_document_encrypted, dps_xml_encrypted, authorized_xml_encrypted,
                        cancellation_xml_encrypted, cancellation_reason_encrypted
                 FROM nfse_documents WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
            )
            .bind(after_id)
            .select_as::<NfseDocRotationRow>()
            .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            after_id = row.id;
            if rotate_doc_row(tx, row).await? {
                rotated += 1;
            }
        }
    }
}

async fn rotate_doc_row(tx: &mut Transaction<'_>, row: NfseDocRotationRow) -> laravel::Result<bool> {
    let taker_doc = rewrap_if_stale(row.taker_document_encrypted)?;
    let dps = rewrap_if_stale(row.dps_xml_encrypted)?;
    let auth = rewrap_if_stale(row.authorized_xml_encrypted)?;
    let cancel_xml = rewrap_if_stale(row.cancellation_xml_encrypted)?;
    let cancel_reason = rewrap_if_stale(row.cancellation_reason_encrypted)?;
    if taker_doc.is_none() && dps.is_none() && auth.is_none() && cancel_xml.is_none() && cancel_reason.is_none() {
        return Ok(false);
    }
    tx.query(
        "UPDATE nfse_documents
         SET taker_document_encrypted = COALESCE($1, taker_document_encrypted),
             dps_xml_encrypted = COALESCE($2, dps_xml_encrypted),
             authorized_xml_encrypted = COALESCE($3, authorized_xml_encrypted),
             cancellation_xml_encrypted = COALESCE($4, cancellation_xml_encrypted),
             cancellation_reason_encrypted = COALESCE($5, cancellation_reason_encrypted),
             updated_at = NOW()
         WHERE firm_id = $6 AND id = $7",
    )
    .bind(taker_doc)
    .bind(dps)
    .bind(auth)
    .bind(cancel_xml)
    .bind(cancel_reason)
    .bind(row.firm_id)
    .bind(row.id)
    .update()
    .await?;
    Ok(true)
}

fn rewrap_if_stale(value: Option<Encrypted<String>>) -> laravel::Result<Option<String>> {
    value
        .filter(Encrypted::uses_previous_key)
        .map(|v| crypt::encrypt_string(v.as_str()))
        .transpose()
}

/// Called inside `actaz.erasure = 'on'` by `services::member_removal` when a firm member is removed.
pub async fn pseudonymize_member_in(firm_id: i64, user_id: i64, pseudonym: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE firm_certificate_usage_logs
         SET user_id = NULL, actor_pseudonym = {pseudonym}
         WHERE firm_id = {firm_id} AND user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE firm_certificates
         SET uploaded_by_user_id = CASE WHEN uploaded_by_user_id = {user_id} THEN NULL ELSE uploaded_by_user_id END,
             revoked_by_user_id = CASE WHEN revoked_by_user_id = {user_id} THEN NULL ELSE revoked_by_user_id END
         WHERE firm_id = {firm_id} AND (uploaded_by_user_id = {user_id} OR revoked_by_user_id = {user_id})"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE firms SET nfse_cert_opted_in_by = NULL WHERE id = {firm_id} AND nfse_cert_opted_in_by = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE firm_nfse_settings
         SET production_confirmed_by = NULLIF(production_confirmed_by, {user_id}),
             ibscbs_reduction_confirmed_by = NULLIF(ibscbs_reduction_confirmed_by, {user_id})
         WHERE firm_id = {firm_id}
           AND (production_confirmed_by = {user_id} OR ibscbs_reduction_confirmed_by = {user_id})"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE nfse_documents
         SET issued_by_user_id = CASE WHEN issued_by_user_id = {user_id} THEN NULL ELSE issued_by_user_id END,
             cancelled_by_user_id = CASE WHEN cancelled_by_user_id = {user_id} THEN NULL ELSE cancelled_by_user_id END
         WHERE firm_id = {firm_id} AND (issued_by_user_id = {user_id} OR cancelled_by_user_id = {user_id})"
    )
    .update()
    .await?;
    Ok(())
}

/// Scrubs personal taker data and XML payloads on `nfse_documents` once a contact passes fiscal
/// retention and is erased by `crm_retention::process` (L3).
pub async fn scrub_contact_on_erasure(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE nfse_documents d
         SET taker_document_encrypted = NULL,
             dps_xml_encrypted = NULL,
             authorized_xml_encrypted = NULL,
             cancellation_xml_encrypted = NULL,
             cancellation_reason_encrypted = NULL,
             rejection_message = NULL,
             rejection_guidance = NULL,
             updated_at = NOW()
         FROM invoices i
         WHERE d.firm_id = {firm_id} AND i.firm_id = d.firm_id
           AND i.id = d.invoice_id AND i.client_contact_id = {contact_id}"
    )
    .update()
    .await?;
    Ok(())
}

/// Blocks cancelling an invoice while a PRODUCTION automated NFS-e is active (`preparada`, `enviando`,
/// `autorizada`, `incerta`, `nao_localizada`, or `cancelando`) so accounting and fiscal records never drift (B4, H2, H3).
/// A note replaced by another also blocks it until the valid substitute is registered (#459).
/// Test-environment (`homologacao`) notes have no fiscal validity and never block cancelling a real invoice.
pub async fn ensure_invoice_cancellable_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
) -> laravel::Result<()> {
    let active_status = tx
        .query(
            "SELECT status FROM nfse_documents
             WHERE firm_id = $1 AND invoice_id = $2 AND environment = 'producao'
               AND status IN ('preparada', 'enviando', 'autorizada', 'incerta', 'nao_localizada', 'cancelando')
             ORDER BY id DESC LIMIT 1 FOR UPDATE",
        )
        .bind(firm_id)
        .bind(invoice_id)
        .scalar::<String>()
        .await?;
    match active_status.as_deref() {
        Some("autorizada") => Err(field_error(
            "reason",
            "Esta fatura possui NFS-e autorizada em Produção. Cancele primeiro a NFS-e na autoridade fiscal para evitar divergência contábil e fiscal.",
        )),
        Some("cancelando") => Err(field_error(
            "reason",
            "Há um cancelamento de NFS-e pendente de confirmação. Consulte o resultado antes de cancelar a fatura.",
        )),
        Some("enviando" | "incerta" | "preparada" | "nao_localizada") => Err(field_error(
            "reason",
            "Há uma transmissão de NFS-e em andamento ou pendente de resolução para esta fatura. Consulte o resultado na autoridade fiscal antes de cancelar a fatura.",
        )),
        _ if substitute_missing_tx(tx, firm_id, invoice_id).await? => Err(field_error(
            "reason",
            "A nota desta fatura foi substituída por outra, que continua válida. Registre a nota substituta na fatura antes de cancelar.",
        )),
        _ => Ok(()),
    }
}

/// Who registers which note by hand.
#[derive(Clone, Copy)]
pub struct ManualRecord<'a> {
    pub number: Option<&'a str>,
    pub user_id: i64,
    pub by_administrator: bool,
}

/// The attempt whose note the authority showed, and the number to record for it.
pub struct SeenNote {
    doc_id: i64,
    pub number: String,
}

/// Blocks manual ADR 0039 `PATCH .../nsfe` recording while a PRODUCTION automated NFS-e is active (B4, H2, H3).
/// The exception is an attempt whose note the authority showed and ActaZ could not fetch: an administrator may
/// register that note. The attempt is returned, for `end_with_manual_record_tx` in the same transaction (#459).
pub async fn ensure_manual_nsfe_allowed_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    record: ManualRecord<'_>,
) -> laravel::Result<Option<SeenNote>> {
    let active = tx
        .query(
            "SELECT id, COALESCE(status = 'incerta' AND rejection_code = $3, FALSE), nfse_number FROM nfse_documents
             WHERE firm_id = $1 AND invoice_id = $2 AND environment = 'producao'
               AND status IN ('preparada', 'enviando', 'autorizada', 'incerta', 'nao_localizada', 'cancelando')
             ORDER BY id FOR UPDATE",
        )
        .bind(firm_id)
        .bind(invoice_id)
        .bind(CODE_NOTE_SEEN)
        .select_as::<(i64, bool, Option<String>)>()
        .await?;
    match active.as_slice() {
        [] => Ok(None),
        [(doc_id, true, seen)] => {
            let number = number_of_seen_note(record, seen.as_deref())?;
            Ok(Some(SeenNote {
                doc_id: *doc_id,
                number,
            }))
        }
        _ => Err(field_error(
            "nsfe_number",
            "Esta fatura possui emissão eletrônica de NFS-e em Produção ativa ou autorizada pelo ActaZ e não aceita registro manual paralelo.",
        )),
    }
}

/// What is registered can never be changed, so a number that differs from the one the authority gave is refused.
/// It is recorded as the authority writes it, because the note itself may still come.
fn number_of_seen_note(record: ManualRecord<'_>, seen: Option<&str>) -> laravel::Result<String> {
    let refusal = match (record.by_administrator, record.number, seen) {
        (false, ..) => {
            "A autoridade fiscal informou uma nota para esta fatura. Apenas administradores do escritório podem registrá-la."
                .to_owned()
        }
        (true, None, _) => "Informe o número e a data da nota que aparecem no portal da autoridade fiscal.".to_owned(),
        (true, Some(typed), Some(seen)) if bare_number(typed) != bare_number(seen) => {
            format!("A autoridade fiscal informou a nota nº {seen}. Confira o número no portal.")
        }
        (true, Some(typed), seen) => return Ok(seen.unwrap_or(bare_number(typed)).to_owned()),
    };
    Err(field_error("nsfe_number", &refusal))
}

/// The note is on the invoice now, so its attempt ends. Needs the lock on `firms`.
pub async fn end_with_manual_record_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    seen: &SeenNote,
    user_id: i64,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE nfse_documents
         SET status = 'encerrada_nota_manual', nfse_number = $1, cancelled_at = NOW(), cancelled_by_user_id = $2,
             revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $3 AND id = $4",
    )
    .bind(&seen.number)
    .bind(user_id)
    .bind(firm_id)
    .bind(seen.doc_id)
    .update()
    .await?;
    let subject = (invoice_id, seen.doc_id);
    audit_document_tx(tx, firm_id, user_id, subject, "finance.nfse.registered_by_hand").await
}

//! Revision-guarded state finalization for `nfse_documents` and production-only `invoices` sync
//! (B3, B4, B5, H2, H3, M1, M7) (#439, ADR 0086).
//!
//! **Lock order invariant:** every multi-table transaction touching `invoices` and `nfse_documents`
//! (claim, authorize, cancel, offline mirror repair, conflict closure, manual NFS-e, invoice cancel)
//! MUST lock `invoices` FIRST (`SELECT ... FROM invoices WHERE firm_id = $1 AND id = $2 FOR UPDATE`),
//! then `nfse_documents`. Keeping one order prevents Postgres deadlocks between concurrent paths.

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};
use serde_json::json;

use crate::models::record_activity;

use super::errors::explain_rejection;
use super::provider::AuthorizedNote;

/// Converts a UTC `Timestamp` to `(year, month, day, hour, minute, second)` in fixed Brasília
/// time (`UTC-03:00`, permanently fixed since Decreto nº 9.772/2019 abolished DST), infallibly.
pub(super) fn brt_datetime_parts(ts: laravel::time::Timestamp) -> (i32, u8, u8, u8, u8, u8) {
    let secs = ts.as_second() - 3 * 3600;
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u8;
    if m <= 2 {
        y += 1;
    }
    (
        y as i32,
        m,
        d,
        (sod / 3600) as u8,
        ((sod % 3600) / 60) as u8,
        (sod % 60) as u8,
    )
}

/// Derives the `YYYY-MM-DD` fiscal issue date in Brasília time (`UTC-03:00`) infallibly — never falls back to a literal date.
pub(super) fn issued_on_brt_date(ts: laravel::time::Timestamp) -> String {
    let (y, m, d, _, _, _) = brt_datetime_parts(ts);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Finalizes an authorized NFS-e with strict revision check (M1), syncing `invoices.nsfe_*` ONLY in
/// `producao` (B4). Locks `invoices` before `nfse_documents`. If syncing to `invoices` fails, still
/// durably persists the authorized XML on `nfse_documents` and logs if the fallback itself fails (B5).
#[allow(clippy::too_many_arguments)]
pub(super) async fn finalize_authorized(
    firm_id: i64,
    invoice_id: i64,
    doc_id: i64,
    expected_rev: i64,
    environment: &str,
    actor_id: i64,
    note: &AuthorizedNote,
) -> laravel::Result<()> {
    let enc_xml = crypt::encrypt_string(&note.xml)?;
    let issued_on = issued_on_brt_date(note.issued_at);
    let tx_res = authorize_and_sync_tx(
        firm_id,
        invoice_id,
        doc_id,
        expected_rev,
        environment,
        note,
        &issued_on,
        &enc_xml,
    )
    .await;
    if let Err(err) = tx_res {
        fallback_persist_with_log(firm_id, invoice_id, doc_id, expected_rev, note, &enc_xml).await;
        return Err(err);
    }
    let meta = json!({ "invoice_id": invoice_id, "nfse_document_id": doc_id, "environment": environment });
    audit_nfse_event(firm_id, actor_id, doc_id, "finance.nfse.authorized", meta).await;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn authorize_and_sync_tx(
    firm_id: i64,
    invoice_id: i64,
    doc_id: i64,
    expected_rev: i64,
    environment: &str,
    note: &AuthorizedNote,
    issued_on: &str,
    enc_xml: &str,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        if environment == "producao" {
            lock_invoice_has_mirror_tx(tx, firm_id, invoice_id).await?;
        }
        mark_doc_authorized_tx(tx, firm_id, doc_id, expected_rev, note, enc_xml).await?;
        if environment == "producao" {
            let mirror_num = note.nfse_number.as_deref().or(note.access_key.as_deref());
            sync_authorized_to_invoice_tx(tx, firm_id, invoice_id, mirror_num, issued_on, enc_xml).await?;
        }
        Ok(())
    })
    .await
}

async fn fallback_persist_with_log(
    firm_id: i64,
    invoice_id: i64,
    doc_id: i64,
    expected_rev: i64,
    note: &AuthorizedNote,
    enc_xml: &str,
) {
    if let Err(fb_err) = persist_authorized_doc_fallback(firm_id, doc_id, expected_rev, note, enc_xml).await {
        tracing::error!(
            firm_id,
            invoice_id,
            doc_id,
            "CRITICAL: failed to persist authorized NFS-e fallback after finalize error: {fb_err}"
        );
    }
}

type StoredMirrorRow = (
    Option<String>,
    Option<String>,
    Option<laravel::time::Timestamp>,
    Option<Encrypted<String>>,
);

/// Repairs a `producao` `autorizada` note whose `invoices.nsfe_*` mirror is empty from the stored
/// encrypted XML, with ZERO network calls. Locks `invoices` first, then `nfse_documents`.
pub(super) async fn repair_invoice_mirror(
    firm_id: i64,
    invoice_id: i64,
    doc_id: i64,
    actor_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| repair_invoice_mirror_tx(tx, firm_id, invoice_id, doc_id).await).await?;
    let meta = json!({ "invoice_id": invoice_id, "nfse_document_id": doc_id });
    audit_nfse_event(firm_id, actor_id, doc_id, "finance.nfse.mirror_repaired", meta).await;
    Ok(())
}

async fn repair_invoice_mirror_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    doc_id: i64,
) -> laravel::Result<()> {
    if lock_invoice_has_mirror_tx(tx, firm_id, invoice_id).await? {
        return Ok(());
    }
    let row = tx
        .query(
            "SELECT nfse_number, access_key, issued_at, authorized_xml_encrypted
             FROM nfse_documents
             WHERE firm_id = $1 AND id = $2 AND invoice_id = $3
               AND environment = 'producao' AND status = 'autorizada' FOR UPDATE",
        )
        .bind(firm_id)
        .bind(doc_id)
        .bind(invoice_id)
        .select_one_as::<StoredMirrorRow>()
        .await?
        .ok_or_else(|| laravel::abort(409))?;
    let issued_at = row
        .2
        .ok_or_else(|| laravel::abort_with(500, "NFS-e autorizada sem data de emissão registrada."))?;
    let xml = row
        .3
        .as_ref()
        .ok_or_else(|| laravel::abort_with(500, "NFS-e autorizada sem XML armazenado."))?;
    let enc_xml = crypt::encrypt_string(xml.as_str())?;
    let issued_on = issued_on_brt_date(issued_at);
    let mirror_num = row.0.as_deref().or(row.1.as_deref());
    sync_authorized_to_invoice_tx(tx, firm_id, invoice_id, mirror_num, &issued_on, &enc_xml).await
}

pub(super) async fn lock_invoice_has_mirror_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
) -> laravel::Result<bool> {
    tx.query(
        "SELECT (nsfe_number IS NOT NULL OR nsfe_issued_on IS NOT NULL OR nsfe_xml_encrypted IS NOT NULL)
         FROM invoices WHERE firm_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(firm_id)
    .bind(invoice_id)
    .scalar::<bool>()
    .await?
    .ok_or_else(|| laravel::abort(404))
}

pub(super) async fn audit_nfse_event(firm_id: i64, actor_id: i64, doc_id: i64, action: &str, meta: serde_json::Value) {
    let _ = record_activity(
        Some(firm_id),
        Some(actor_id),
        action,
        Some("nfse_document"),
        Some(doc_id),
        meta,
    )
    .await;
}

async fn mark_doc_authorized_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    note: &AuthorizedNote,
    enc_xml: &str,
) -> laravel::Result<()> {
    let updated = tx
        .query(
            "UPDATE nfse_documents
             SET status = 'autorizada', access_key = $1, nfse_number = $2, issued_at = $3,
                 authorized_xml_encrypted = $4, rejection_code = NULL, rejection_message = NULL,
                 rejection_guidance = NULL, last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
             WHERE firm_id = $5 AND id = $6 AND status IN ('enviando', 'incerta') AND revision = $7",
        )
        .bind(note.access_key.as_deref())
        .bind(note.nfse_number.as_deref())
        .bind(note.issued_at)
        .bind(enc_xml)
        .bind(firm_id)
        .bind(doc_id)
        .bind(expected_rev)
        .update()
        .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}

async fn persist_authorized_doc_fallback(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    note: &AuthorizedNote,
    enc_xml: &str,
) -> laravel::Result<()> {
    db::transaction(async |tx| mark_doc_authorized_tx(tx, firm_id, doc_id, expected_rev, note, enc_xml).await).await
}

async fn sync_authorized_to_invoice_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    nfse_number: Option<&str>,
    issued_on: &str,
    enc_xml: &str,
) -> laravel::Result<()> {
    tx.query("SELECT set_config('actaz.invoice_nsfe_write','on',true)")
        .statement()
        .await?;
    tx.query("SELECT set_config('actaz.invoice_nsfe_replace','on',true)")
        .statement()
        .await?;
    let updated = tx
        .query(
            "UPDATE invoices
             SET nsfe_number = $1, nsfe_issued_on = $2::date, nsfe_xml_encrypted = $3
             WHERE firm_id = $4 AND id = $5",
        )
        .bind(nfse_number)
        .bind(issued_on)
        .bind(enc_xml)
        .bind(firm_id)
        .bind(invoice_id)
        .update()
        .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}

pub(super) async fn finalize_validated_only(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
    summary: &str,
    raw_xml: &str,
) -> laravel::Result<()> {
    let enc_xml = crypt::encrypt_string(raw_xml)?;
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'validada_teste', authorized_xml_encrypted = {enc_xml},
             rejection_code = 'VALIDADA_TESTE', rejection_message = {summary},
             rejection_guidance = 'Modo de validação em teste (sem valor fiscal): nenhuma nota fiscal foi criada. Para emitir uma nota real, ative o ambiente de Produção após conferência.',
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'enviando' AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    let _ = record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.validated_only",
        Some("nfse_document"),
        Some(doc_id),
        json!({ "nfse_document_id": doc_id }),
    )
    .await;
    Ok(())
}

pub(super) async fn finalize_rejected(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
    code: &str,
    raw_message: &str,
) -> laravel::Result<()> {
    let plain = explain_rejection(code, raw_message);
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'rejeitada', rejection_code = {plain.code}, rejection_message = {plain.message},
             rejection_guidance = {plain.guidance}, last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status IN ('enviando', 'incerta') AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    let _ = record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.rejected",
        Some("nfse_document"),
        Some(doc_id),
        json!({ "nfse_document_id": doc_id, "code": plain.code }),
    )
    .await;
    Ok(())
}

pub(super) async fn mark_uncertain(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
    code: Option<&str>,
    message: Option<&str>,
) -> laravel::Result<()> {
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'incerta', rejection_code = COALESCE({code}, rejection_code),
             rejection_message = COALESCE({message}, rejection_message),
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'enviando' AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    let _ = record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.uncertain",
        Some("nfse_document"),
        Some(doc_id),
        json!({ "nfse_document_id": doc_id }),
    )
    .await;
    Ok(())
}

/// Transitions `incerta` -> active `nao_localizada` after provider lookup returned 404 (H3).
pub(super) async fn mark_not_found(firm_id: i64, doc_id: i64, expected_rev: i64, actor_id: i64) -> laravel::Result<()> {
    let msg =
        "A consulta retornou 404 (não localizada), o que não comprova que o envio anterior não tenha sido processado.";
    let guidance = "Você pode reenviar o mesmo XML assinado (mesmo número de DPS); se a tentativa anterior tiver sido autorizada, a autoridade recusará a duplicidade e o ActaZ recuperará a nota.";
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'nao_localizada', rejection_code = 'NAO_LOCALIZADA',
             rejection_message = {msg}, rejection_guidance = {guidance},
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'incerta' AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    let _ = record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.not_found_on_lookup",
        Some("nfse_document"),
        Some(doc_id),
        json!({ "nfse_document_id": doc_id }),
    )
    .await;
    Ok(())
}

/// Keeps the document in `incerta` when the note found on the authority does not match our invoice,
/// while STILL storing the returned XML and access key encrypted so no authorized answer is discarded (B1, #4).
pub(super) async fn mark_identity_conflict(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
    note: &AuthorizedNote,
    detail: &str,
) -> laravel::Result<()> {
    let enc_xml = crypt::encrypt_string(&note.xml)?;
    let access_key = note.access_key.as_deref();
    let nfse_number = note.nfse_number.as_deref();
    let issued_at = note.issued_at;
    let guidance = "Confira no portal da NFS-e qual nota usou este número. Um administrador pode encerrar esta tentativa em conflito e configurar uma série exclusiva de DPS que nenhum outro sistema utilize antes de emitir novamente.";
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'incerta',
             access_key = COALESCE({access_key}, access_key),
             nfse_number = COALESCE({nfse_number}, nfse_number),
             issued_at = COALESCE({issued_at}, issued_at),
             authorized_xml_encrypted = {enc_xml},
             rejection_code = 'CONFLITO_NOTA',
             rejection_message = {detail}, rejection_guidance = {guidance},
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status IN ('enviando', 'incerta') AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    audit_nfse_event(
        firm_id,
        actor_id,
        doc_id,
        "finance.nfse.identity_conflict",
        json!({ "nfse_document_id": doc_id }),
    )
    .await;
    Ok(())
}

pub(super) async fn touch_last_checked(firm_id: i64, doc_id: i64, expected_rev: i64) -> laravel::Result<()> {
    let updated = db::query!(
        "UPDATE nfse_documents
         SET last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}

//! Revision-guarded state finalization for `nfse_documents` and production-only `invoices` sync
//! (B3, B4, B5, H2, H3, M1, M7) (#439, ADR 0086).

use laravel::crypt;
use laravel::db::{self, Transaction};
use serde_json::json;

use crate::models::record_activity;

use super::errors::explain_rejection;
use super::provider::AuthorizedNote;

/// Finalizes an authorized NFS-e with strict revision check (M1), syncing `invoices.nsfe_*` ONLY in
/// `producao` (B4). If syncing to `invoices` unexpectedly fails, still durably persists the
/// authorized XML on `nfse_documents` so an authorized tax-authority response is NEVER lost (B5).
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
    let issued_on = note
        .issued_at
        .in_tz("America/Sao_Paulo")
        .map(|zdt| zdt.date().to_string())
        .unwrap_or_else(|_| "2026-12-22".to_owned());
    let tx_res = db::transaction(async |tx| {
        mark_doc_authorized_tx(tx, firm_id, doc_id, expected_rev, note, &enc_xml).await?;
        if environment == "producao" {
            let mirror_num = note.nfse_number.as_deref().or(note.access_key.as_deref());
            sync_authorized_to_invoice_tx(tx, firm_id, invoice_id, mirror_num, &issued_on, &enc_xml).await?;
        }
        Ok(())
    })
    .await;
    if let Err(err) = tx_res {
        let _ = persist_authorized_doc_fallback(firm_id, doc_id, expected_rev, note, &enc_xml).await;
        return Err(err);
    }
    let _ = record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.authorized",
        Some("nfse_document"),
        Some(doc_id),
        json!({ "invoice_id": invoice_id, "nfse_document_id": doc_id, "environment": environment }),
    )
    .await;
    Ok(())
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

/// Keeps the document in `incerta` when the note found on the authority does not match our invoice (B1).
pub(super) async fn mark_identity_conflict(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
    detail: &str,
) -> laravel::Result<()> {
    let guidance = "Confira no portal da NFS-e qual nota usou este número e avance o próximo número da DPS nas configurações antes de qualquer nova emissão.";
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'incerta', rejection_code = 'CONFLITO_NOTA',
             rejection_message = {detail}, rejection_guidance = {guidance},
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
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
        "finance.nfse.identity_conflict",
        Some("nfse_document"),
        Some(doc_id),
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

/// Atomically moves `autorizada -> cancelando` before calling the tax authority (H2, M1).
pub(super) async fn begin_cancellation(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    reason_code: &str,
    reason_text: &str,
) -> laravel::Result<i64> {
    let enc_reason = crypt::encrypt_string(reason_text)?;
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'cancelando', cancellation_reason_code = {reason_code},
             cancellation_reason_encrypted = {enc_reason},
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'autorizada' AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(expected_rev + 1)
}

pub(super) async fn revert_cancellation_to_authorized(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
) -> laravel::Result<()> {
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'autorizada', cancellation_reason_code = NULL,
             cancellation_reason_encrypted = NULL,
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'cancelando' AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}

/// Marks `cancelando -> cancelada` and clears the `invoices.nsfe_*` mirror in `producao` (B3, H2, M1).
#[allow(clippy::too_many_arguments)]
pub(super) async fn mark_cancelled(
    firm_id: i64,
    invoice_id: i64,
    doc_id: i64,
    expected_rev: i64,
    environment: &str,
    actor_id: i64,
    event_xml: &str,
) -> laravel::Result<()> {
    let enc_xml = crypt::encrypt_string(event_xml)?;
    db::transaction(async |tx| {
        update_doc_cancelled_tx(tx, firm_id, doc_id, expected_rev, actor_id, &enc_xml).await?;
        if environment == "producao" {
            clear_invoice_nsfe_mirror_tx(tx, firm_id, invoice_id).await?;
        }
        Ok(())
    })
    .await?;
    let _ = record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.cancelled",
        Some("nfse_document"),
        Some(doc_id),
        json!({ "nfse_document_id": doc_id }),
    )
    .await;
    Ok(())
}

async fn update_doc_cancelled_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
    enc_xml: &str,
) -> laravel::Result<()> {
    let updated = tx
        .query(
            "UPDATE nfse_documents
             SET status = 'cancelada', cancellation_xml_encrypted = $1,
                 cancelled_at = NOW(), cancelled_by_user_id = $2,
                 last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
             WHERE firm_id = $3 AND id = $4 AND status = 'cancelando' AND revision = $5",
        )
        .bind(enc_xml)
        .bind(actor_id)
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

async fn clear_invoice_nsfe_mirror_tx(tx: &mut Transaction<'_>, firm_id: i64, invoice_id: i64) -> laravel::Result<()> {
    tx.query("SELECT set_config('actaz.invoice_nsfe_replace','on',true)")
        .statement()
        .await?;
    tx.query(
        "UPDATE invoices
         SET nsfe_number = NULL, nsfe_issued_on = NULL, nsfe_xml_encrypted = NULL
         WHERE firm_id = $1 AND id = $2",
    )
    .bind(firm_id)
    .bind(invoice_id)
    .update()
    .await?;
    Ok(())
}

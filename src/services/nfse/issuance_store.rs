//! Atomic database persistence and state transitions for `nfse_documents` (#439, ADR 0086).

use laravel::crypt;
use laravel::db::{self, Transaction};
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::record_activity;

use super::errors::explain_rejection;
use super::issuance::build_emission_payload;
use super::preview::InvoiceForNfse;
use super::provider::{AuthorizedNote, NfseEmissionPayload, NfseProvider};
use super::settings::FirmNfseSettings;

#[derive(db::FromRow)]
pub(super) struct UncertainDocRow {
    pub id: i64,
    pub environment: String,
    pub status: String,
    pub dps_series: String,
    pub dps_number: i64,
    pub dps_id: String,
}

pub(super) struct ClaimedSlot {
    pub doc_id: i64,
    pub dps_id: String,
    pub payload: NfseEmissionPayload,
}

pub(super) async fn load_uncertain_doc(firm_id: i64, invoice_id: i64) -> laravel::Result<UncertainDocRow> {
    let doc = db::query!(
        "SELECT id, environment, status, dps_series, dps_number, dps_id
         FROM nfse_documents WHERE firm_id = {firm_id} AND invoice_id = {invoice_id}
         ORDER BY id DESC LIMIT 1"
    )
    .select_one_as::<UncertainDocRow>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    if doc.status != "incerta" {
        return Err(invalid(
            "nfse",
            "A consulta de resultado só se aplica a notas em estado 'incerta'.",
        ));
    }
    Ok(doc)
}

pub(super) async fn claim_emission_slot(
    firm_id: i64,
    invoice_id: i64,
    actor_id: i64,
    inv: &InvoiceForNfse,
    settings: &FirmNfseSettings,
    taker: Option<super::xml::TakerData>,
    provider: &dyn NfseProvider,
) -> laravel::Result<ClaimedSlot> {
    db::transaction(async |tx| {
        lock_invoice_and_check_active_tx(tx, firm_id, invoice_id).await?;
        if let Some(reused) =
            try_reuse_not_found_doc_tx(tx, firm_id, invoice_id, actor_id, inv, settings, taker.clone()).await?
        {
            return Ok(reused);
        }
        allocate_new_doc_tx(tx, firm_id, invoice_id, actor_id, inv, settings, taker, provider).await
    })
    .await
}

#[allow(clippy::too_many_arguments)]
async fn allocate_new_doc_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    actor_id: i64,
    inv: &InvoiceForNfse,
    settings: &FirmNfseSettings,
    taker: Option<super::xml::TakerData>,
    provider: &dyn NfseProvider,
) -> laravel::Result<ClaimedSlot> {
    let (series, next_num, env) = allocate_dps_number_tx(tx, firm_id).await?;
    let payload = build_emission_payload(inv, settings, &series, next_num, &env, taker)?;
    let dps_id = provider
        .deterministic_document_id(&payload)
        .map_err(|_| laravel::abort(422))?;
    let doc_id = insert_prepared_doc_tx(
        tx,
        firm_id,
        invoice_id,
        provider.code(),
        &env,
        &series,
        next_num,
        &dps_id,
        actor_id,
    )
    .await?;
    Ok(ClaimedSlot {
        doc_id,
        dps_id,
        payload,
    })
}

/// After an `incerta` lookup returns 404 (`NAO_LOCALIZADA`), the first POST may still be in flight.
/// Reuses the exact same `(dps_series, dps_number, dps_id)` so the tax authority rejects any duplicate
/// instead of authorizing two NFS-e for one invoice (ADR 0086).
#[allow(clippy::too_many_arguments)]
async fn try_reuse_not_found_doc_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    actor_id: i64,
    inv: &InvoiceForNfse,
    settings: &FirmNfseSettings,
    taker: Option<super::xml::TakerData>,
) -> laravel::Result<Option<ClaimedSlot>> {
    let prior = tx
        .query(
            "SELECT id, status, rejection_code, dps_series, dps_number, dps_id, environment
             FROM nfse_documents WHERE firm_id = $1 AND invoice_id = $2
             ORDER BY id DESC LIMIT 1 FOR UPDATE",
        )
        .bind(firm_id)
        .bind(invoice_id)
        .select_one_as::<(i64, String, Option<String>, String, i64, String, String)>()
        .await?;
    let Some((doc_id, status, code, series, number, dps_id, env)) = prior else {
        return Ok(None);
    };
    if status != "rejeitada" || code.as_deref() != Some("NAO_LOCALIZADA") {
        return Ok(None);
    }
    let payload = build_emission_payload(inv, settings, &series, number, &env, taker)?;
    reopen_not_found_doc_tx(tx, firm_id, doc_id, actor_id).await?;
    Ok(Some(ClaimedSlot {
        doc_id,
        dps_id,
        payload,
    }))
}

async fn reopen_not_found_doc_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    doc_id: i64,
    actor_id: i64,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE nfse_documents
         SET status = 'preparada', rejection_code = NULL, rejection_message = NULL,
             rejection_guidance = NULL, issued_by_user_id = $1, revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $2 AND id = $3 AND status = 'rejeitada' AND rejection_code = 'NAO_LOCALIZADA'",
    )
    .bind(actor_id)
    .bind(firm_id)
    .bind(doc_id)
    .update()
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn insert_prepared_doc_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    provider_code: &str,
    env: &str,
    series: &str,
    next_num: i64,
    dps_id: &str,
    actor_id: i64,
) -> laravel::Result<i64> {
    tx.query(
        "INSERT INTO nfse_documents (
            firm_id, invoice_id, provider, environment, status, dps_series, dps_number, dps_id,
            issued_by_user_id, created_at, updated_at
         ) VALUES ($1,$2,$3,$4,'preparada',$5,$6,$7,$8,NOW(),NOW()) RETURNING id",
    )
    .bind(firm_id)
    .bind(invoice_id)
    .bind(provider_code)
    .bind(env)
    .bind(series)
    .bind(next_num)
    .bind(dps_id)
    .bind(actor_id)
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

async fn lock_invoice_and_check_active_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
) -> laravel::Result<()> {
    let status = tx
        .query("SELECT status FROM invoices WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(invoice_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if status != "emitida" {
        return Err(invalid("nfse", "Apenas faturas emitidas podem gerar NFS-e."));
    }
    let existing = tx
        .query(
            "SELECT status FROM nfse_documents
             WHERE firm_id = $1 AND invoice_id = $2
               AND status IN ('preparada', 'enviando', 'autorizada', 'incerta')
             LIMIT 1 FOR UPDATE",
        )
        .bind(firm_id)
        .bind(invoice_id)
        .scalar::<String>()
        .await?;
    if let Some(st) = existing {
        let msg = format!("Já existe uma NFS-e em estado '{st}' para esta fatura.");
        return Err(invalid("nfse", &msg));
    }
    Ok(())
}

async fn allocate_dps_number_tx(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<(String, i64, String)> {
    let row = tx
        .query(
            "SELECT enabled, dps_series, next_dps_number, environment
             FROM firm_nfse_settings WHERE firm_id = $1 FOR UPDATE",
        )
        .bind(firm_id)
        .select_one_as::<(bool, Option<String>, i64, String)>()
        .await?
        .ok_or_else(|| invalid("nfse", "Configure a emissão de NFS-e antes de emitir."))?;
    if !row.0 {
        return Err(invalid("nfse", "A emissão eletrônica de NFS-e está desativada."));
    }
    let series = row
        .1
        .filter(|v| !v.is_empty())
        .ok_or_else(|| invalid("dps_series", "Informe a série da DPS/RPS nas configurações de NFS-e."))?;
    tx.query(
        "UPDATE firm_nfse_settings SET next_dps_number = next_dps_number + 1, updated_at = NOW() WHERE firm_id = $1",
    )
    .bind(firm_id)
    .update()
    .await?;
    Ok((series, row.2, row.3))
}

pub(super) async fn store_signed_dps_and_mark_sending(
    firm_id: i64,
    doc_id: i64,
    signed_xml: &str,
) -> laravel::Result<()> {
    let enc = crypt::encrypt_string(signed_xml)?;
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'enviando', dps_xml_encrypted = {enc}, revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'preparada'"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}

pub(super) async fn finalize_authorized(
    firm_id: i64,
    invoice_id: i64,
    doc_id: i64,
    actor_id: i64,
    note: &AuthorizedNote,
) -> laravel::Result<()> {
    let enc_xml = crypt::encrypt_string(&note.xml)?;
    let issued_on = note
        .issued_at
        .in_tz("America/Sao_Paulo")
        .map(|zdt| zdt.date().to_string())
        .unwrap_or_else(|_| "2026-12-22".to_owned());
    db::transaction(async |tx| {
        mark_doc_authorized_tx(tx, firm_id, doc_id, note, &enc_xml).await?;
        sync_authorized_to_invoice_tx(tx, firm_id, invoice_id, &note.nfse_number, &issued_on, &enc_xml).await
    })
    .await?;
    record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.authorized",
        Some("nfse_document"),
        Some(doc_id),
        json!({ "invoice_id": invoice_id, "nfse_document_id": doc_id }),
    )
    .await?;
    Ok(())
}

async fn mark_doc_authorized_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    doc_id: i64,
    note: &AuthorizedNote,
    enc_xml: &str,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE nfse_documents
         SET status = 'autorizada', access_key = $1, nfse_number = $2, issued_at = $3,
             authorized_xml_encrypted = $4, rejection_code = NULL, rejection_message = NULL,
             rejection_guidance = NULL, last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $5 AND id = $6 AND status IN ('enviando', 'incerta')",
    )
    .bind(note.access_key.as_deref())
    .bind(&note.nfse_number)
    .bind(note.issued_at)
    .bind(enc_xml)
    .bind(firm_id)
    .bind(doc_id)
    .update()
    .await?;
    Ok(())
}

async fn sync_authorized_to_invoice_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    nfse_number: &str,
    issued_on: &str,
    enc_xml: &str,
) -> laravel::Result<()> {
    tx.query("SELECT set_config('actaz.invoice_nsfe_write','on',true)")
        .statement()
        .await?;
    tx.query(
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
    Ok(())
}

pub(super) async fn finalize_validated_only(
    firm_id: i64,
    doc_id: i64,
    actor_id: i64,
    summary: &str,
    raw_xml: &str,
) -> laravel::Result<()> {
    let enc_xml = crypt::encrypt_string(raw_xml)?;
    db::query!(
        "UPDATE nfse_documents
         SET status = 'validada_teste', authorized_xml_encrypted = {enc_xml},
             rejection_code = 'VALIDADA_TESTE', rejection_message = {summary},
             rejection_guidance = 'Modo de validação em teste: nenhuma nota fiscal foi criada. Para emitir uma nota real, ative o ambiente de Produção após conferência.',
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'enviando'"
    )
    .update()
    .await?;
    record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.validated_only",
        Some("nfse_document"),
        Some(doc_id),
        json!({ "nfse_document_id": doc_id }),
    )
    .await?;
    Ok(())
}

pub(super) async fn finalize_rejected(
    firm_id: i64,
    doc_id: i64,
    actor_id: i64,
    code: &str,
    raw_message: &str,
) -> laravel::Result<()> {
    let plain = explain_rejection(code, raw_message);
    db::query!(
        "UPDATE nfse_documents
         SET status = 'rejeitada', rejection_code = {plain.code}, rejection_message = {plain.message},
             rejection_guidance = {plain.guidance}, last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status IN ('enviando', 'incerta')"
    )
    .update()
    .await?;
    record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.rejected",
        Some("nfse_document"),
        Some(doc_id),
        json!({ "nfse_document_id": doc_id, "code": plain.code }),
    )
    .await?;
    Ok(())
}

pub(super) async fn mark_uncertain(firm_id: i64, doc_id: i64, actor_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE nfse_documents
         SET status = 'incerta', last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'enviando'"
    )
    .update()
    .await?;
    record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.uncertain",
        Some("nfse_document"),
        Some(doc_id),
        json!({ "nfse_document_id": doc_id }),
    )
    .await?;
    Ok(())
}

pub(super) async fn touch_last_checked(firm_id: i64, doc_id: i64) -> laravel::Result<()> {
    db::query!("UPDATE nfse_documents SET last_checked_at = NOW(), updated_at = NOW() WHERE firm_id = {firm_id} AND id = {doc_id}")
        .update()
        .await?;
    Ok(())
}

pub(super) async fn mark_cancelled(
    firm_id: i64,
    doc_id: i64,
    actor_id: i64,
    reason_code: &str,
    reason_text: &str,
    event_xml: &str,
) -> laravel::Result<()> {
    let enc_xml = crypt::encrypt_string(event_xml)?;
    let enc_reason = crypt::encrypt_string(reason_text)?;
    db::query!(
        "UPDATE nfse_documents
         SET status = 'cancelada', cancellation_reason_code = {reason_code},
             cancellation_reason_encrypted = {enc_reason}, cancellation_xml_encrypted = {enc_xml},
             cancelled_at = NOW(), cancelled_by_user_id = {actor_id}, revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'autorizada'"
    )
    .update()
    .await?;
    record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.cancelled",
        Some("nfse_document"),
        Some(doc_id),
        json!({ "nfse_document_id": doc_id, "reason_code": reason_code }),
    )
    .await?;
    Ok(())
}

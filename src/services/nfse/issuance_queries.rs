//! Stale in-flight recovery (B5) and read loaders for `nfse_documents` (#439, ADR 0086).

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};

use crate::models::deadline_workflow::invalid;

/// Seconds before an in-flight `preparada`, `enviando`, or `cancelando` row is eligible for stale recovery (B5, #3).
pub const STALE_INFLIGHT_SECS: i64 = 120;

#[derive(db::FromRow)]
pub(super) struct StoredDocRow {
    pub id: i64,
    pub provider: String,
    pub environment: String,
    pub status: String,
    pub dps_series: String,
    pub dps_number: i64,
    pub dps_id: String,
    pub issuer_cnpj: String,
    pub taker_document_encrypted: Option<Encrypted<String>>,
    pub service_gross_cents: i64,
    pub access_key: Option<String>,
    pub nfse_number: Option<String>,
    pub revision: i64,
    pub is_stale: bool,
}

/// Automatically promotes any stale `enviando` row (> `STALE_INFLIGHT_SECS`) to `incerta` (B5).
pub(super) async fn recover_stale_sending_for_invoice(firm_id: i64, invoice_id: i64) -> laravel::Result<u64> {
    db::query!(
        "UPDATE nfse_documents
         SET status = 'incerta',
             rejection_code = 'ENVIO_INTERROMPIDO',
             rejection_message = 'A transmissão anterior foi interrompida antes da resposta. Consulte o resultado na autoridade fiscal antes de qualquer nova ação.',
             revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND invoice_id = {invoice_id}
           AND status = 'enviando'
           AND updated_at < NOW() - make_interval(secs => {STALE_INFLIGHT_SECS}::double precision)"
    )
    .update()
    .await
}

/// Finds a `producao` `autorizada` document whose `invoices.nsfe_*` mirror is empty so lookup can
/// repair it locally from stored XML with zero network calls (#1).
pub(super) async fn find_out_of_sync_authorized_doc(firm_id: i64, invoice_id: i64) -> laravel::Result<Option<i64>> {
    db::query!(
        "SELECT d.id
         FROM nfse_documents d
         JOIN invoices i ON i.firm_id = d.firm_id AND i.id = d.invoice_id
         WHERE d.firm_id = {firm_id} AND d.invoice_id = {invoice_id}
           AND d.environment = 'producao' AND d.status = 'autorizada'
           AND d.authorized_xml_encrypted IS NOT NULL
           AND i.nsfe_number IS NULL AND i.nsfe_issued_on IS NULL AND i.nsfe_xml_encrypted IS NULL
         ORDER BY d.id DESC LIMIT 1"
    )
    .scalar::<i64>()
    .await
}

/// Loads the latest document eligible for reconciliation (`incerta`, stale `enviando`, or stale `cancelando`).
pub(super) async fn load_reconcilable_doc(firm_id: i64, invoice_id: i64) -> laravel::Result<StoredDocRow> {
    recover_stale_sending_for_invoice(firm_id, invoice_id).await?;
    let doc = db::query!(
        "SELECT id, provider, environment, status, dps_series, dps_number, dps_id,
                issuer_cnpj, taker_document_encrypted, service_gross_cents, access_key, nfse_number, revision,
                (updated_at < NOW() - make_interval(secs => {STALE_INFLIGHT_SECS}::double precision)) AS is_stale
         FROM nfse_documents
         WHERE firm_id = {firm_id} AND invoice_id = {invoice_id}
           AND status IN ('incerta', 'cancelando')
         ORDER BY (environment = 'producao') DESC, id DESC LIMIT 1"
    )
    .select_one_as::<StoredDocRow>()
    .await?
    .ok_or_else(|| {
        invalid(
            "nfse",
            "Não há NFS-e em situação 'NFS-e incerta' ou 'Cancelamento pendente' para consultar nesta fatura.",
        )
    })?;
    if doc.status == "cancelando" && !doc.is_stale {
        return Err(invalid(
            "nfse",
            "Aguarde pelo menos 2 minutos após o envio do cancelamento antes de consultar os eventos na autoridade fiscal.",
        ));
    }
    Ok(doc)
}

/// Loads the latest authorized document for cancellation (M2).
pub(super) async fn load_authorized_doc_for_cancel(firm_id: i64, invoice_id: i64) -> laravel::Result<StoredDocRow> {
    let doc = db::query!(
        "SELECT id, provider, environment, status, dps_series, dps_number, dps_id,
                issuer_cnpj, taker_document_encrypted, service_gross_cents, access_key, nfse_number, revision,
                FALSE AS is_stale
         FROM nfse_documents
         WHERE firm_id = {firm_id} AND invoice_id = {invoice_id} AND status = 'autorizada'
         ORDER BY (environment = 'producao') DESC, id DESC LIMIT 1"
    )
    .select_one_as::<StoredDocRow>()
    .await?
    .ok_or_else(|| {
        invalid(
            "reason_text",
            "Apenas uma NFS-e autorizada pode ser cancelada na autoridade fiscal.",
        )
    })?;
    Ok(doc)
}

pub(super) async fn promote_stale_sending_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE nfse_documents
         SET status = 'incerta',
             rejection_code = 'ENVIO_INTERROMPIDO',
             rejection_message = 'A transmissão anterior foi interrompida antes da resposta. Consulte o resultado na autoridade fiscal.',
             revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $1 AND id = $2 AND status = 'enviando' AND revision = $3",
    )
    .bind(firm_id)
    .bind(doc_id)
    .bind(expected_rev)
    .update()
    .await?;
    Ok(())
}

pub(super) async fn store_signed_dps_and_mark_sending(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    signed_xml: &str,
) -> laravel::Result<i64> {
    let enc = crypt::encrypt_string(signed_xml)?;
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'enviando', dps_xml_encrypted = {enc}, revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'preparada' AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(expected_rev + 1)
}

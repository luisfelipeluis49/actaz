//! Stale in-flight recovery (B5) and read loaders for `nfse_documents` (#439, ADR 0086).

use laravel::db;

use crate::models::deadline_workflow::invalid;

/// Seconds before an in-flight `preparada` or `enviando` row is considered stale/abandoned (B5).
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
    pub taker_document_digits: Option<String>,
    pub service_gross_cents: i64,
    pub access_key: Option<String>,
    pub nfse_number: Option<String>,
    pub revision: i64,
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

/// Loads the latest document eligible for reconciliation (`incerta`, stale `enviando`, or `cancelando`).
pub(super) async fn load_reconcilable_doc(firm_id: i64, invoice_id: i64) -> laravel::Result<StoredDocRow> {
    recover_stale_sending_for_invoice(firm_id, invoice_id).await?;
    let doc = db::query!(
        "SELECT id, provider, environment, status, dps_series, dps_number, dps_id,
                issuer_cnpj, taker_document_digits, service_gross_cents, access_key, nfse_number, revision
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
            "Não há NFS-e em estado 'incerta' ou 'cancelando' para consultar nesta fatura.",
        )
    })?;
    Ok(doc)
}

/// Loads the latest authorized document for cancellation (M2).
pub(super) async fn load_authorized_doc_for_cancel(firm_id: i64, invoice_id: i64) -> laravel::Result<StoredDocRow> {
    let doc = db::query!(
        "SELECT id, provider, environment, status, dps_series, dps_number, dps_id,
                issuer_cnpj, taker_document_digits, service_gross_cents, access_key, nfse_number, revision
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

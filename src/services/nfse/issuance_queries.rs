//! Stale in-flight recovery (B5) and read loaders for `nfse_documents` (#439, ADR 0086).

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};
use laravel::time::Timestamp;

use crate::models::deadline_workflow::invalid;

use super::state_notes::{
    CODE_CANCEL_NOT_FOUND, CODE_CANCEL_UNCONFIRMED, CODE_CONFLICT, CODE_LOOKUP_UNANSWERED, CODE_NOTE_SEEN,
};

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
    pub dps_xml_encrypted: Option<Encrypted<String>>,
    pub access_key: Option<String>,
    pub nfse_number: Option<String>,
    pub rejection_code: Option<String>,
    pub nothing_sent: bool,
    pub last_request_at: Option<Timestamp>,
    pub revision: i64,
    /// More than `STALE_INFLIGHT_SECS` since the last request that was sent.
    pub is_stale: bool,
}

impl StoredDocRow {
    pub(super) fn has_code(&self, code: &str) -> bool {
        self.rejection_code.as_deref() == Some(code)
    }

    /// The authority showed a note under this number. Only the note itself or an administrator ends that.
    pub(super) fn has_known_note(&self) -> bool {
        self.has_code(CODE_CONFLICT) || self.has_code(CODE_NOTE_SEEN)
    }

    /// A `cancelando` document that still shows why the authority refused the last request.
    pub(super) fn has_stored_refusal(&self) -> bool {
        self.rejection_code.as_deref().is_some_and(|code| {
            !matches!(
                code,
                CODE_CANCEL_NOT_FOUND | CODE_CANCEL_UNCONFIRMED | CODE_LOOKUP_UNANSWERED
            )
        })
    }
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
           AND COALESCE(last_request_at, updated_at) < NOW() - make_interval(secs => {STALE_INFLIGHT_SECS}::double precision)"
    )
    .update()
    .await
}

/// Finds a `producao` `autorizada` document whose `invoices.nsfe_*` mirror is empty so lookup can
/// repair it locally from stored XML with zero network calls (#1). When `document_id` is given,
/// checks only that specific document scoped to `(firm_id, invoice_id)`.
pub(super) async fn find_out_of_sync_authorized_doc(
    firm_id: i64,
    invoice_id: i64,
    document_id: Option<i64>,
) -> laravel::Result<Option<i64>> {
    if let Some(doc_id) = document_id {
        return db::query!(
            "SELECT d.id
             FROM nfse_documents d
             JOIN invoices i ON i.firm_id = d.firm_id AND i.id = d.invoice_id
             WHERE d.firm_id = {firm_id} AND d.invoice_id = {invoice_id} AND d.id = {doc_id}
               AND d.environment = 'producao' AND d.status = 'autorizada'
               AND d.authorized_xml_encrypted IS NOT NULL
               AND i.nsfe_number IS NULL AND i.nsfe_issued_on IS NULL AND i.nsfe_xml_encrypted IS NULL"
        )
        .scalar::<i64>()
        .await;
    }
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

/// Loads the document eligible for reconciliation (`incerta`, `nao_localizada`, stale `enviando`, or stale `cancelando`).
/// When `document_id` is supplied, targets that exact row scoped strictly to `(firm_id, invoice_id)` (404 if absent).
pub(super) async fn load_reconcilable_doc(
    firm_id: i64,
    invoice_id: i64,
    document_id: Option<i64>,
) -> laravel::Result<StoredDocRow> {
    recover_stale_sending_for_invoice(firm_id, invoice_id).await?;
    let doc = if let Some(doc_id) = document_id {
        load_reconcilable_doc_by_id(firm_id, invoice_id, doc_id).await?
    } else {
        load_latest_reconcilable_doc(firm_id, invoice_id).await?
    };
    if doc.status == "cancelando" && !doc.is_stale {
        return Err(invalid(
            "nfse",
            "Aguarde pelo menos 2 minutos após o envio do cancelamento antes de consultar os eventos na autoridade fiscal.",
        ));
    }
    Ok(doc)
}

async fn load_reconcilable_doc_by_id(firm_id: i64, invoice_id: i64, doc_id: i64) -> laravel::Result<StoredDocRow> {
    let doc = db::query!(
        "SELECT id, provider, environment, status, dps_series, dps_number, dps_id,
                issuer_cnpj, taker_document_encrypted, service_gross_cents, dps_xml_encrypted,
                access_key, nfse_number, rejection_code, nothing_sent, last_request_at, revision,
                (COALESCE(last_request_at, updated_at) < NOW() - make_interval(secs => {STALE_INFLIGHT_SECS}::double precision)) AS is_stale
         FROM nfse_documents
         WHERE firm_id = {firm_id} AND invoice_id = {invoice_id} AND id = {doc_id}"
    )
    .select_one_as::<StoredDocRow>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    if !matches!(doc.status.as_str(), "incerta" | "nao_localizada" | "cancelando") {
        return Err(invalid(
            "nfse",
            "O documento informado não está em situação 'NFS-e incerta', 'Não localizada' ou 'Cancelamento pendente' para consulta.",
        ));
    }
    Ok(doc)
}

async fn load_latest_reconcilable_doc(firm_id: i64, invoice_id: i64) -> laravel::Result<StoredDocRow> {
    db::query!(
        "SELECT id, provider, environment, status, dps_series, dps_number, dps_id,
                issuer_cnpj, taker_document_encrypted, service_gross_cents, dps_xml_encrypted,
                access_key, nfse_number, rejection_code, nothing_sent, last_request_at, revision,
                (COALESCE(last_request_at, updated_at) < NOW() - make_interval(secs => {STALE_INFLIGHT_SECS}::double precision)) AS is_stale
         FROM nfse_documents
         WHERE firm_id = {firm_id} AND invoice_id = {invoice_id}
           AND status IN ('incerta', 'nao_localizada', 'cancelando')
         ORDER BY (environment = 'producao') DESC, reopened_late DESC, id DESC LIMIT 1"
    )
    .select_one_as::<StoredDocRow>()
    .await?
    .ok_or_else(|| {
        invalid(
            "nfse",
            "Não há NFS-e em situação 'NFS-e incerta', 'Não localizada' ou 'Cancelamento pendente' para consultar nesta fatura.",
        )
    })
}

/// Loads the latest authorized document (or stale `cancelando` > 120s for safe retry) for cancellation (M1, M2).
pub(super) async fn load_authorized_doc_for_cancel(firm_id: i64, invoice_id: i64) -> laravel::Result<StoredDocRow> {
    let doc = db::query!(
        "SELECT id, provider, environment, status, dps_series, dps_number, dps_id,
                issuer_cnpj, taker_document_encrypted, service_gross_cents, dps_xml_encrypted,
                access_key, nfse_number, rejection_code, nothing_sent, last_request_at, revision,
                (COALESCE(last_request_at, updated_at) < NOW() - make_interval(secs => {STALE_INFLIGHT_SECS}::double precision)) AS is_stale
         FROM nfse_documents
         WHERE firm_id = {firm_id} AND invoice_id = {invoice_id} AND status IN ('autorizada', 'cancelando')
         ORDER BY (environment = 'producao') DESC, id DESC LIMIT 1"
    )
    .select_one_as::<StoredDocRow>()
    .await?
    .ok_or_else(|| {
        invalid(
            "reason_text",
            "Apenas uma NFS-e autorizada (ou com cancelamento pendente há mais de 2 minutos) pode ser cancelada na autoridade fiscal.",
        )
    })?;
    if doc.status == "cancelando" && !doc.is_stale {
        return Err(invalid(
            "reason_text",
            "Já há um cancelamento em processamento. Aguarde pelo menos 2 minutos antes de consultar ou tentar cancelar novamente.",
        ));
    }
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

/// Marks the request as leaving before it leaves, so an interruption can never read as "nothing sent". Keeps the total
/// that the preview announced: the reply is compared with it.
pub(super) async fn store_signed_dps_and_mark_sending(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    (signed_xml, announced_total_cents): (&str, Option<i64>),
) -> laravel::Result<i64> {
    let enc = crypt::encrypt_string(signed_xml)?;
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'enviando', dps_xml_encrypted = {enc}, nothing_sent = FALSE, last_request_at = NOW(),
             announced_total_cents = {announced_total_cents},
             revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'preparada' AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(expected_rev + 1)
}

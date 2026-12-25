//! Document summary queries, badge labels, encrypted authorized XML download, and XML-sourced
//! printable document assembly for `nfse_documents` (#439, ADR 0086).

use std::collections::BTreeMap;

use laravel::crypt::Encrypted;
use laravel::db;
use serde::Serialize;

use crate::services::pdf::Document;

use super::contract::PrintableSource;
use super::issuance_queries::STALE_INFLIGHT_SECS;
use super::preview::load_invoice_any_issued;

/// User-facing pt-BR label for every `nfse_documents.status`, matching the UI badges in `invoicing.ts`.
pub fn nfse_status_label_pt_br(status: &str) -> &'static str {
    match status {
        "preparada" => "NFS-e preparada",
        "enviando" => "NFS-e enviando",
        "autorizada" => "NFS-e autorizada",
        "rejeitada" => "NFS-e rejeitada",
        "incerta" => "NFS-e incerta",
        "nao_localizada" => "Não localizada (reenvio mesmo número)",
        "cancelando" => "Cancelamento pendente",
        "cancelada" => "NFS-e cancelada",
        "validada_teste" => "Validada em teste (SEM VALOR FISCAL)",
        "encerrada_conflito" => "Encerrada por conflito de identidade",
        "descartada" => "Descartada (nada foi enviado)",
        "encerrada_sem_nota" => "Encerrada sem nota",
        "encerrada_nota_manual" => "Encerrada: nota registrada na fatura",
        _ => "Em processamento",
    }
}

/// Latest NFS-e document summary attached to an invoice row in the invoicing list.
#[derive(Clone, Debug, Serialize, db::FromRow)]
pub struct NfseDocumentSummary {
    pub id: i64,
    pub invoice_id: i64,
    pub provider: String,
    pub environment: String,
    pub status: String,
    pub dps_id: String,
    pub access_key: Option<String>,
    pub nfse_number: Option<String>,
    pub issued_at: Option<String>,
    pub rejection_code: Option<String>,
    pub rejection_message: Option<String>,
    pub rejection_guidance: Option<String>,
    pub cancelled_at: Option<String>,
    pub cancellation_reason_code: Option<String>,
    pub has_authorized_xml: bool,
    pub invoice_out_of_sync: bool,
    /// A `preparada`, `enviando`, or `cancelando` row whose last request is older than `STALE_INFLIGHT_SECS` (M1).
    pub is_stale: bool,
    /// No request of this document ever left ActaZ.
    pub nothing_sent: bool,
    /// The authority clearly had no note, long enough after the last request for an administrator to close it.
    pub not_found_confirmed: bool,
    /// The authority replaced this cancelled note by another one, which is valid.
    pub replaced: bool,
    /// The note of this attempt came after somebody had closed it. No other one is issued for the invoice.
    pub reopened_late: bool,
    /// Total of a valid note with CBS and IBS, only when it is not the one the preview announced.
    pub differing_total_cents: Option<String>,
    /// ISS of a valid note, only when the authority calculated another one than ActaZ.
    pub differing_iss_cents: Option<String>,
    /// ISS that ActaZ calculated for the note.
    pub announced_iss_cents: Option<String>,
}

/// Returns a map of `invoice_id -> primary NfseDocumentSummary` for all firm invoices.
/// Prefers an active production document, then a closed production one that still limits the invoice (#459),
/// then any unresolved document (including `homologacao` `incerta`/`cancelando`/`nao_localizada`/`enviando` so
/// it is never hidden behind another terminal production note), then production history, then latest id (#14).
/// Of two active ones, the attempt that a late note reopened comes first: it blocks the other.
pub async fn latest_documents_by_invoice(firm_id: i64) -> laravel::Result<BTreeMap<i64, NfseDocumentSummary>> {
    let rows = db::query!(
        "SELECT DISTINCT ON (d.invoice_id)
            d.id, d.invoice_id, d.provider, d.environment, d.status, d.dps_id, d.access_key, d.nfse_number,
            d.issued_at::text AS issued_at, d.rejection_code, d.rejection_message, d.rejection_guidance,
            d.cancelled_at::text AS cancelled_at, d.cancellation_reason_code,
            (d.authorized_xml_encrypted IS NOT NULL) AS has_authorized_xml,
            (d.environment = 'producao' AND d.status = 'autorizada'
             AND i.nsfe_number IS NULL AND i.nsfe_issued_on IS NULL AND i.nsfe_xml_encrypted IS NULL) AS invoice_out_of_sync,
            (d.status IN ('preparada', 'enviando', 'cancelando')
             AND COALESCE(d.last_request_at, d.updated_at) < NOW() - make_interval(secs => {STALE_INFLIGHT_SECS}::double precision)) AS is_stale,
            d.nothing_sent, (d.not_found_confirmed_at IS NOT NULL) AS not_found_confirmed,
            (d.status = 'cancelada' AND COALESCE(d.rejection_code, '') = 'NOTA_SUBSTITUIDA') AS replaced, d.reopened_late,
            (CASE WHEN d.status <> 'cancelada' AND d.note_total_cents <> d.announced_total_cents THEN d.note_total_cents END)::text AS differing_total_cents,
            (CASE WHEN d.status <> 'cancelada' AND d.note_iss_cents <> d.announced_iss_cents THEN d.note_iss_cents END)::text AS differing_iss_cents,
            d.announced_iss_cents::text AS announced_iss_cents
         FROM nfse_documents d
         JOIN invoices i ON i.firm_id = d.firm_id AND i.id = d.invoice_id
         WHERE d.firm_id = {firm_id}
         ORDER BY d.invoice_id,
                  (d.environment = 'producao' AND d.status NOT IN ('cancelada', 'rejeitada', 'encerrada_conflito', 'descartada', 'encerrada_sem_nota', 'encerrada_nota_manual')) DESC,
                  (d.environment = 'producao' AND (d.status IN ('encerrada_sem_nota', 'encerrada_nota_manual')
                      OR (d.status = 'encerrada_conflito' AND d.reopened_late)
                      OR (d.status = 'cancelada' AND COALESCE(d.rejection_code, '') = 'NOTA_SUBSTITUIDA'))) DESC,
                  (d.status IN ('incerta', 'cancelando', 'nao_localizada', 'enviando', 'preparada')) DESC,
                  (d.reopened_late AND d.status = 'incerta') DESC,
                  (d.environment = 'producao') DESC,
                  d.id DESC"
    )
    .select_as::<NfseDocumentSummary>()
    .await?;
    Ok(rows.into_iter().map(|row| (row.invoice_id, row)).collect())
}

/// Returns the latest `homologacao` document per invoice so an active/uncertain test note is also
/// exposed alongside an active production note when both exist (#14). A test whose answer named a note comes before
/// later tests, because somebody has to look for that note at the authority (#459).
pub async fn latest_test_documents_by_invoice(firm_id: i64) -> laravel::Result<BTreeMap<i64, NfseDocumentSummary>> {
    let rows = db::query!(
        "SELECT DISTINCT ON (d.invoice_id)
            d.id, d.invoice_id, d.provider, d.environment, d.status, d.dps_id, d.access_key, d.nfse_number,
            d.issued_at::text AS issued_at, d.rejection_code, d.rejection_message, d.rejection_guidance,
            d.cancelled_at::text AS cancelled_at, d.cancellation_reason_code,
            (d.authorized_xml_encrypted IS NOT NULL) AS has_authorized_xml,
            FALSE AS invoice_out_of_sync,
            (d.status IN ('preparada', 'enviando', 'cancelando')
             AND COALESCE(d.last_request_at, d.updated_at) < NOW() - make_interval(secs => {STALE_INFLIGHT_SECS}::double precision)) AS is_stale,
            d.nothing_sent, (d.not_found_confirmed_at IS NOT NULL) AS not_found_confirmed,
            (d.status = 'cancelada' AND COALESCE(d.rejection_code, '') = 'NOTA_SUBSTITUIDA') AS replaced, d.reopened_late,
            (CASE WHEN d.status <> 'cancelada' AND d.note_total_cents <> d.announced_total_cents THEN d.note_total_cents END)::text AS differing_total_cents,
            (CASE WHEN d.status <> 'cancelada' AND d.note_iss_cents <> d.announced_iss_cents THEN d.note_iss_cents END)::text AS differing_iss_cents,
            d.announced_iss_cents::text AS announced_iss_cents
         FROM nfse_documents d
         JOIN invoices i ON i.firm_id = d.firm_id AND i.id = d.invoice_id
         WHERE d.firm_id = {firm_id} AND d.environment = 'homologacao'
         ORDER BY d.invoice_id, (d.reopened_late AND d.status = 'incerta') DESC, (d.status = 'incerta') DESC,
                  (COALESCE(d.rejection_code, '') = 'TESTE_COM_NOTA') DESC, d.id DESC"
    )
    .select_as::<NfseDocumentSummary>()
    .await?;
    Ok(rows.into_iter().map(|row| (row.invoice_id, row)).collect())
}

pub(crate) async fn load_doc_summary_by_id(firm_id: i64, doc_id: i64) -> laravel::Result<Option<NfseDocumentSummary>> {
    db::query!(
        "SELECT d.id, d.invoice_id, d.provider, d.environment, d.status, d.dps_id, d.access_key, d.nfse_number,
                d.issued_at::text AS issued_at, d.rejection_code, d.rejection_message, d.rejection_guidance,
                d.cancelled_at::text AS cancelled_at, d.cancellation_reason_code,
                (d.authorized_xml_encrypted IS NOT NULL) AS has_authorized_xml,
                (d.environment = 'producao' AND d.status = 'autorizada'
                 AND i.nsfe_number IS NULL AND i.nsfe_issued_on IS NULL AND i.nsfe_xml_encrypted IS NULL) AS invoice_out_of_sync,
                (d.status IN ('preparada', 'enviando', 'cancelando')
                 AND COALESCE(d.last_request_at, d.updated_at) < NOW() - make_interval(secs => {STALE_INFLIGHT_SECS}::double precision)) AS is_stale,
            d.nothing_sent, (d.not_found_confirmed_at IS NOT NULL) AS not_found_confirmed,
            (d.status = 'cancelada' AND COALESCE(d.rejection_code, '') = 'NOTA_SUBSTITUIDA') AS replaced, d.reopened_late,
            (CASE WHEN d.status <> 'cancelada' AND d.note_total_cents <> d.announced_total_cents THEN d.note_total_cents END)::text AS differing_total_cents,
            (CASE WHEN d.status <> 'cancelada' AND d.note_iss_cents <> d.announced_iss_cents THEN d.note_iss_cents END)::text AS differing_iss_cents,
            d.announced_iss_cents::text AS announced_iss_cents
         FROM nfse_documents d
         JOIN invoices i ON i.firm_id = d.firm_id AND i.id = d.invoice_id
         WHERE d.firm_id = {firm_id} AND d.id = {doc_id}"
    )
    .select_one_as::<NfseDocumentSummary>()
    .await
}

pub(crate) async fn latest_doc_for_invoice(
    firm_id: i64,
    invoice_id: i64,
) -> laravel::Result<Option<NfseDocumentSummary>> {
    db::query!(
        "SELECT d.id, d.invoice_id, d.provider, d.environment, d.status, d.dps_id, d.access_key, d.nfse_number,
                d.issued_at::text AS issued_at, d.rejection_code, d.rejection_message, d.rejection_guidance,
                d.cancelled_at::text AS cancelled_at, d.cancellation_reason_code,
                (d.authorized_xml_encrypted IS NOT NULL) AS has_authorized_xml,
                (d.environment = 'producao' AND d.status = 'autorizada'
                 AND i.nsfe_number IS NULL AND i.nsfe_issued_on IS NULL AND i.nsfe_xml_encrypted IS NULL) AS invoice_out_of_sync,
                (d.status IN ('preparada', 'enviando', 'cancelando')
                 AND COALESCE(d.last_request_at, d.updated_at) < NOW() - make_interval(secs => {STALE_INFLIGHT_SECS}::double precision)) AS is_stale,
            d.nothing_sent, (d.not_found_confirmed_at IS NOT NULL) AS not_found_confirmed,
            (d.status = 'cancelada' AND COALESCE(d.rejection_code, '') = 'NOTA_SUBSTITUIDA') AS replaced, d.reopened_late,
            (CASE WHEN d.status <> 'cancelada' AND d.note_total_cents <> d.announced_total_cents THEN d.note_total_cents END)::text AS differing_total_cents,
            (CASE WHEN d.status <> 'cancelada' AND d.note_iss_cents <> d.announced_iss_cents THEN d.note_iss_cents END)::text AS differing_iss_cents,
            d.announced_iss_cents::text AS announced_iss_cents
         FROM nfse_documents d
         JOIN invoices i ON i.firm_id = d.firm_id AND i.id = d.invoice_id
         WHERE d.firm_id = {firm_id} AND d.invoice_id = {invoice_id}
         ORDER BY (d.environment = 'producao') DESC,
                  (d.status IN ('autorizada', 'cancelando', 'cancelada')) DESC, d.id DESC LIMIT 1"
    )
    .select_one_as::<NfseDocumentSummary>()
    .await
}

pub(crate) async fn latest_doc_for_invoice_env(
    firm_id: i64,
    invoice_id: i64,
    environment: &str,
) -> laravel::Result<Option<NfseDocumentSummary>> {
    db::query!(
        "SELECT d.id, d.invoice_id, d.provider, d.environment, d.status, d.dps_id, d.access_key, d.nfse_number,
                d.issued_at::text AS issued_at, d.rejection_code, d.rejection_message, d.rejection_guidance,
                d.cancelled_at::text AS cancelled_at, d.cancellation_reason_code,
                (d.authorized_xml_encrypted IS NOT NULL) AS has_authorized_xml,
                (d.environment = 'producao' AND d.status = 'autorizada'
                 AND i.nsfe_number IS NULL AND i.nsfe_issued_on IS NULL AND i.nsfe_xml_encrypted IS NULL) AS invoice_out_of_sync,
                (d.status IN ('preparada', 'enviando', 'cancelando')
                 AND COALESCE(d.last_request_at, d.updated_at) < NOW() - make_interval(secs => {STALE_INFLIGHT_SECS}::double precision)) AS is_stale,
            d.nothing_sent, (d.not_found_confirmed_at IS NOT NULL) AS not_found_confirmed,
            (d.status = 'cancelada' AND COALESCE(d.rejection_code, '') = 'NOTA_SUBSTITUIDA') AS replaced, d.reopened_late,
            (CASE WHEN d.status <> 'cancelada' AND d.note_total_cents <> d.announced_total_cents THEN d.note_total_cents END)::text AS differing_total_cents,
            (CASE WHEN d.status <> 'cancelada' AND d.note_iss_cents <> d.announced_iss_cents THEN d.note_iss_cents END)::text AS differing_iss_cents,
            d.announced_iss_cents::text AS announced_iss_cents
         FROM nfse_documents d
         JOIN invoices i ON i.firm_id = d.firm_id AND i.id = d.invoice_id
         WHERE d.firm_id = {firm_id} AND d.invoice_id = {invoice_id} AND d.environment = {environment}
         ORDER BY (d.reopened_late AND d.status = 'incerta') DESC, d.id DESC LIMIT 1"
    )
    .select_one_as::<NfseDocumentSummary>()
    .await
}

/// Returns decrypted authorized XML for an invoice's valid NFS-e document, scoped to `firm_id`.
pub async fn authorized_xml_for_invoice(firm_id: i64, invoice_id: i64) -> laravel::Result<Option<(String, String)>> {
    let row = db::query!(
        "SELECT COALESCE(nfse_number, dps_id) AS label, authorized_xml_encrypted
         FROM nfse_documents
         WHERE firm_id = {firm_id} AND invoice_id = {invoice_id}
           AND status IN ('autorizada', 'cancelada', 'cancelando')
           AND authorized_xml_encrypted IS NOT NULL
         ORDER BY (environment = 'producao') DESC, id DESC LIMIT 1"
    )
    .select_one_as::<(String, Option<Encrypted<String>>)>()
    .await?;
    Ok(row.and_then(|(label, xml)| xml.map(|val| (label, val.as_str().to_owned()))))
}

/// Builds the client's printable document from the stored authorized XML, laid out by the provider
/// that issued the note (M5).
pub async fn printable_document_for_invoice(firm_id: i64, invoice_id: i64) -> laravel::Result<Document> {
    let inv = load_invoice_any_issued(firm_id, invoice_id).await?;
    let doc = latest_doc_for_invoice(firm_id, invoice_id)
        .await?
        .filter(|d| matches!(d.status.as_str(), "autorizada" | "cancelada" | "cancelando"))
        .ok_or_else(|| laravel::abort(404))?;
    let xml = load_authorized_xml_by_doc_id(firm_id, doc.id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let provider = super::resolve_provider_by_code(firm_id, &doc.provider).ok_or_else(|| laravel::abort(500))?;
    let invoice_fee_net = inv.gross_cents - inv.withheld_cents();
    provider
        .printable_document(&PrintableSource {
            xml: &xml,
            environment: &doc.environment,
            status: &doc.status,
            document_id: &doc.dps_id,
            access_key: doc.access_key.as_deref(),
            nfse_number: doc.nfse_number.as_deref(),
            issued_at: doc.issued_at.as_deref(),
            fallback_issuer_name: &inv.firm_name,
            fallback_taker_name: &inv.client_name,
            invoice_net_cents: Some(invoice_fee_net),
        })
        .map_err(|_| laravel::abort(500))
}

async fn load_authorized_xml_by_doc_id(firm_id: i64, doc_id: i64) -> laravel::Result<Option<String>> {
    let row =
        db::query!("SELECT authorized_xml_encrypted FROM nfse_documents WHERE firm_id = {firm_id} AND id = {doc_id}")
            .select_one_as::<(Option<Encrypted<String>>,)>()
            .await?;
    Ok(row.and_then(|(v,)| v.map(|enc| enc.as_str().to_owned())))
}

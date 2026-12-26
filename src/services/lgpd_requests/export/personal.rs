//! What the firm keeps about the person beside the CRM and case records: the CPF or CNPJ on their invoices, the bank
//! details for money held for them, the reminders to contact them and their own LGPD requests.

use std::fmt::Write as _;

use laravel::db::{self, FromRow};
use serde::Serialize;

use crate::services::client_documents::readable;
use crate::services::client_funds;
use crate::support::lenient_encrypted::NOT_READABLE;

#[derive(Serialize)]
pub struct PersonalRecords {
    pub payer_document: Option<ExportedPayerDocument>,
    /// An older CPF or CNPJ that waits for a person to check it (ADR 0096).
    pub document_to_review: Option<String>,
    /// Where the money held for the client is to be paid.
    pub bank_details: Option<String>,
    pub follow_ups: Vec<ExportedFollowUp>,
    pub rights_requests: Vec<ExportedRightsRequest>,
}

#[derive(Serialize)]
pub struct ExportedPayerDocument {
    /// `cpf` or `cnpj`.
    pub kind: String,
    pub number: String,
}

/// An internal reminder to contact the person. It holds dates and a status, no text.
#[derive(Serialize, FromRow)]
pub struct ExportedFollowUp {
    pub due_on: String,
    pub status: String,
}

/// The person's own request to exercise a right. The reasons and the answers of the firm are not repeated here.
#[derive(Serialize, FromRow)]
pub struct ExportedRightsRequest {
    pub request_type: String,
    pub channel: String,
    pub received_on: String,
    pub status: String,
}

pub(super) async fn load_personal_records(firm_id: i64, contact_id: i64) -> laravel::Result<PersonalRecords> {
    Ok(PersonalRecords {
        payer_document: load_payer_document(firm_id, contact_id).await?,
        document_to_review: load_document_to_review(firm_id, contact_id).await?,
        bank_details: client_funds::bank_details(firm_id, contact_id)
            .await?
            .exported("client_fund_bank_details", contact_id),
        follow_ups: load_follow_ups(firm_id, contact_id).await?,
        rights_requests: load_rights_requests(firm_id, contact_id).await?,
    })
}

/// The person learns of a number that the firm has and could not read (#519).
fn readable_or_said(raw: &str) -> String {
    readable(raw).unwrap_or_else(|| NOT_READABLE.to_owned())
}

async fn load_payer_document(firm_id: i64, contact_id: i64) -> laravel::Result<Option<ExportedPayerDocument>> {
    let row = db::query!(
        "SELECT document_kind, document_encrypted FROM finance_contact_documents
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .select_one_as::<(String, String)>()
    .await?;
    Ok(row.map(|(kind, raw)| ExportedPayerDocument {
        kind,
        number: readable_or_said(&raw),
    }))
}

async fn load_document_to_review(firm_id: i64, contact_id: i64) -> laravel::Result<Option<String>> {
    let raw = db::query!("SELECT tax_document_encrypted FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id}")
        .scalar::<Option<String>>()
        .await?
        .flatten();
    Ok(raw.as_deref().map(readable_or_said))
}

async fn load_follow_ups(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedFollowUp>> {
    db::query!(
        "SELECT due_on::text AS due_on, status FROM follow_ups
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}
         ORDER BY due_on ASC, id ASC"
    )
    .select_as::<ExportedFollowUp>()
    .await
}

async fn load_rights_requests(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedRightsRequest>> {
    db::query!(
        "SELECT request_type, channel, received_on::text AS received_on, status FROM data_subject_requests
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}
         ORDER BY received_on ASC, id ASC"
    )
    .select_as::<ExportedRightsRequest>()
    .await
}

fn follow_up_label(status: &str) -> &str {
    match status {
        "pending" => "agendado",
        "due" => "pendente",
        "done" => "concluído",
        "cancelled" => "cancelado",
        other => other,
    }
}

fn request_type_label(request_type: &str) -> &str {
    match request_type {
        "confirmacao" => "confirmação de tratamento",
        "acesso" => "acesso aos dados",
        "correcao" => "correção de dados",
        "anonimizacao_bloqueio_eliminacao" => "anonimização, bloqueio ou eliminação",
        "portabilidade" => "portabilidade",
        "eliminacao" => "eliminação (consentimento)",
        "informacao_compartilhamento" => "informação sobre compartilhamento",
        "revogacao_consentimento" => "revogação de consentimento",
        other => other,
    }
}

fn request_status_label(status: &str) -> &str {
    match status {
        "recebida" => "recebida",
        "identidade_pendente" => "identidade pendente",
        "em_analise" => "em análise",
        "atendida" => "atendida",
        "negada_parcial" => "atendida parcialmente (retenção legal)",
        "negada" => "recusada",
        "cancelada" => "cancelada",
        other => other,
    }
}

/// The last numbered parts of the readable report.
pub(super) fn write_personal_records(out: &mut String, records: &PersonalRecords) {
    if let Some(details) = &records.bank_details {
        let _ = writeln!(out, "17. DADOS BANCÁRIOS PARA REPASSE: {details}");
    }
    let _ = writeln!(out, "18. LEMBRETES DE CONTATO: {}", records.follow_ups.len());
    for follow_up in &records.follow_ups {
        let status = follow_up_label(&follow_up.status);
        let _ = writeln!(out, "- {} — {status}", follow_up.due_on);
    }
    let _ = writeln!(out, "19. SOLICITAÇÕES LGPD: {}", records.rights_requests.len());
    for request in &records.rights_requests {
        let kind = request_type_label(&request.request_type);
        let status = request_status_label(&request.status);
        let _ = writeln!(out, "- {} — {kind} — {status}", request.received_on);
    }
}

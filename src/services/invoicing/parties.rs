//! Who bills and who pays, as the client's invoice names them (#519).
use laravel::crypt::Encrypted;
use laravel::db;
use serde::Serialize;

use crate::support::br_documents::{format_cnpj, format_cpf};

#[derive(Debug, Clone, Serialize)]
pub struct InvoiceParties {
    pub firm: Party,
    pub client: Party,
}

#[derive(Debug, Clone, Serialize)]
pub struct Party {
    pub name: String,
    /// `CPF 000.000.000-00` or `CNPJ 00.000.000/0000-00`.
    pub document: Option<String>,
    /// Registration at the OAB, address and phone; only of the firm.
    pub contact: Vec<String>,
}

type FirmRow = (String, Option<String>, Option<String>, Option<String>, Option<String>);

pub async fn parties(firm_id: i64, client_id: i64) -> laravel::Result<InvoiceParties> {
    let (name, cnpj, oab, address, phone) = db::query!(
        "SELECT f.name,(SELECT s.cnpj FROM firm_nfse_settings s WHERE s.firm_id=f.id),f.oab_registration,f.address,f.phone
         FROM firms f WHERE f.id={firm_id}"
    )
    .select_one_as::<FirmRow>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let contact = [oab, address, phone].into_iter().flatten();
    let firm = Party {
        name,
        document: cnpj.map(|cnpj| format!("CNPJ {}", format_cnpj(&cnpj))),
        contact: contact.filter(|line| !line.trim().is_empty()).collect(),
    };
    let client = db::query!("SELECT name FROM contacts WHERE firm_id={firm_id} AND id={client_id}")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let client = Party {
        name: client,
        document: client_document(firm_id, client_id).await?,
        contact: Vec::new(),
    };
    Ok(InvoiceParties { firm, client })
}

/// The one place where an invoice reads the client's CPF or CNPJ. #525 gives the whole ERP one function for it, which
/// then takes the place of this query.
async fn client_document(firm_id: i64, client_id: i64) -> laravel::Result<Option<String>> {
    let stored = db::query!(
        "SELECT document_kind,document_encrypted FROM finance_contact_documents WHERE firm_id={firm_id} AND contact_id={client_id}"
    )
    .select_one_as::<(String, Encrypted<String>)>()
    .await?;
    Ok(stored.map(|(kind, number)| match kind.as_str() {
        "cpf" => format!("CPF {}", format_cpf(number.as_str())),
        _ => format!("CNPJ {}", format_cnpj(number.as_str())),
    }))
}

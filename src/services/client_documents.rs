//! The CPF or CNPJ of a contact. `finance_contact_documents` is its one place for the whole firm: invoices, NFS-e,
//! charges, retention, document templates and the page of the client read and write it here (#519, ADR 0095).

use std::collections::HashMap;

use laravel::crypt;
use laravel::db::{self, Transaction};
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::services::contact_match_keys;
use crate::support::blind_index::ContactMatchKind;
use crate::support::br_documents::{format_cnpj, format_cpf, parse_cnpj, parse_cpf};

const CPF: &str = "cpf";
const CNPJ: &str = "cnpj";

/// A CPF or CNPJ that passed its check digits.
#[derive(Clone, PartialEq, Eq)]
pub struct ClientDocument {
    kind: &'static str,
    number: String,
}

impl ClientDocument {
    /// The kind follows from the number: 11 digits or 14 characters, which may hold letters since July 2026.
    pub fn parse(typed: &str) -> Option<Self> {
        parse_cpf(typed)
            .map(|number| Self { kind: CPF, number })
            .or_else(|| parse_cnpj(typed).map(|number| Self { kind: CNPJ, number }))
    }

    /// For a form that asks for one kind.
    pub fn of_kind(kind: &str, typed: &str) -> laravel::Result<Self> {
        Self::parse(typed)
            .filter(|document| document.kind == kind)
            .ok_or_else(|| invalid("document", invalid_document_message(kind == CNPJ)))
    }

    pub fn kind(&self) -> &'static str {
        self.kind
    }

    pub fn number(&self) -> &str {
        &self.number
    }

    pub fn is_company(&self) -> bool {
        self.kind == CNPJ
    }

    /// `000.000.000-00` or `00.000.000/0000-00`.
    pub fn formatted(&self) -> String {
        if self.is_company() {
            format_cnpj(&self.number)
        } else {
            format_cpf(&self.number)
        }
    }

    pub fn masked(&self) -> String {
        masked_number(&self.number)
    }
}

pub fn invalid_document_message(is_company: bool) -> &'static str {
    if is_company {
        "Este CNPJ não é válido. Confira os números e as letras."
    } else {
        "Este CPF não é válido. Confira os números."
    }
}

/// `None` for a value that no key of the app opens. It counts as missing, so that one bad row does not stop a whole page.
pub(crate) fn readable(encrypted: &str) -> Option<String> {
    crypt::decrypt_string(encrypted).ok()
}

fn stored_document(encrypted: &str) -> Option<ClientDocument> {
    readable(encrypted).and_then(|number| ClientDocument::parse(&number))
}

/// `••••1234`. For a number that may be no valid CPF or CNPJ too.
pub fn masked_number(number: &str) -> String {
    let skipped = number.chars().count().saturating_sub(4);
    format!("••••{}", number.chars().skip(skipped).collect::<String>())
}

pub async fn find(firm_id: i64, contact_id: i64) -> laravel::Result<Option<ClientDocument>> {
    let stored = db::query!(
        "SELECT document_encrypted FROM finance_contact_documents WHERE firm_id={firm_id} AND contact_id={contact_id}"
    )
    .scalar::<String>()
    .await?;
    Ok(stored.as_deref().and_then(stored_document))
}

/// The last four digits of each contact's document, for a list or a report.
pub async fn masked_by_contact(firm_id: i64) -> laravel::Result<HashMap<i64, String>> {
    let rows =
        db::query!("SELECT contact_id, document_encrypted FROM finance_contact_documents WHERE firm_id={firm_id}")
            .select_as::<(i64, String)>()
            .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(contact_id, raw)| Some((contact_id, masked_number(&readable(&raw)?))))
        .collect())
}

/// The last four digits of each number that waits for a person, see `number_to_review`.
pub async fn to_review_by_contact(firm_id: i64) -> laravel::Result<HashMap<i64, String>> {
    let rows = db::query!(
        "SELECT id, tax_document_encrypted FROM contacts
         WHERE firm_id={firm_id} AND tax_document_encrypted IS NOT NULL AND anonymized_at IS NULL"
    )
    .select_as::<(i64, String)>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|(contact_id, raw)| (contact_id, masked_old_number(&raw)))
        .collect())
}

fn masked_old_number(encrypted: &str) -> String {
    masked_number(&readable(encrypted).unwrap_or_default())
}

/// Who writes: the member as the row keeps them, and the user as the activity log does. A capture has neither.
#[derive(Clone, Copy, Default)]
pub struct Writer {
    pub member_id: Option<i64>,
    pub user_id: Option<i64>,
}

pub async fn save(firm_id: i64, contact_id: i64, document: &ClientDocument, writer: Writer) -> laravel::Result<()> {
    db::transaction(async |tx| save_tx(tx, (firm_id, contact_id), document, writer).await).await
}

/// Stores the document. An older number on the contact goes only when it is the same one: another number waits for a
/// person, and only the form of the client shows it (`forget_old_number_tx`).
pub async fn save_tx(
    tx: &mut Transaction<'_>,
    (firm_id, contact_id): (i64, i64),
    document: &ClientDocument,
    writer: Writer,
) -> laravel::Result<()> {
    let encrypted = crypt::encrypt_string(&document.number)?;
    let old_number = tx
        .query("SELECT tax_document_encrypted FROM contacts WHERE firm_id=$1 AND id=$2 FOR NO KEY UPDATE")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<Option<String>>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    forget_answers_of_another_document(tx, firm_id, contact_id, &document.number).await?;
    // `updated_at` is also the revision that an open page answers for, so each save needs its own moment.
    tx.query(
        "INSERT INTO finance_contact_documents(firm_id,contact_id,document_kind,document_encrypted,updated_by)
         VALUES($1,$2,$3,$4,$5) ON CONFLICT(firm_id,contact_id) DO UPDATE SET document_kind=EXCLUDED.document_kind,
            document_encrypted=EXCLUDED.document_encrypted,updated_by=EXCLUDED.updated_by,updated_at=clock_timestamp()",
    )
    .bind(firm_id)
    .bind(contact_id)
    .bind(document.kind)
    .bind(encrypted)
    .bind(writer.member_id)
    .insert()
    .await?;
    if old_number.as_deref().and_then(stored_document).as_ref() == Some(document) {
        forget_old_number_tx(tx, (firm_id, contact_id)).await?;
    }
    contact_match_keys::recompute_for_contact(tx, firm_id, contact_id).await?;
    log_change(tx, (firm_id, contact_id), document.kind, writer.user_id).await
}

pub(crate) async fn forget_old_number_tx(
    tx: &mut Transaction<'_>,
    (firm_id, contact_id): (i64, i64),
) -> laravel::Result<()> {
    tx.query("UPDATE contacts SET tax_document_encrypted=NULL WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(contact_id)
        .update()
        .await?;
    Ok(())
}

/// The log says that the document changed and whether it is a CPF or a CNPJ, never the number.
async fn log_change(
    tx: &mut Transaction<'_>,
    (firm_id, contact_id): (i64, i64),
    kind: &str,
    user_id: Option<i64>,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO activity_log(firm_id,user_id,action,subject_type,subject_id,metadata,created_at)
         VALUES($1,$2,'finance.payer_document.updated','Contact',$3,$4,now())",
    )
    .bind(firm_id)
    .bind(user_id)
    .bind(contact_id)
    .bind(json!({"kind": kind}))
    .insert()
    .await?;
    Ok(())
}

/// The tax answers and the address belong to the CPF or CNPJ they were given for. Another number starts without them,
/// so no note goes out with the answers of somebody else (#459).
async fn forget_answers_of_another_document(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    document: &str,
) -> laravel::Result<()> {
    let stored = tx
        .query("SELECT document_encrypted FROM finance_contact_documents WHERE firm_id=$1 AND contact_id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<String>()
        .await?;
    if stored.is_none_or(|stored| readable(&stored).as_deref() == Some(document)) {
        return Ok(());
    }
    tx.query(
        "UPDATE finance_contact_documents SET address_encrypted=NULL, personal_use=NULL, public_body_level=NULL,
            federal_state_company=NULL, csll_agreement=NULL
         WHERE firm_id=$1 AND contact_id=$2",
    )
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;
    Ok(())
}

/// Another contact of the firm with the same document.
#[derive(serde::Serialize)]
pub struct KnownContact {
    pub id: i64,
    pub name: String,
    pub contact_type: String,
}

pub async fn others_with(
    firm_id: i64,
    document: &ClientDocument,
    except: Option<i64>,
) -> laravel::Result<Vec<KnownContact>> {
    let candidates = contact_match_keys::lookup_db(firm_id, ContactMatchKind::Document, &document.number).await?;
    let mut known = Vec::new();
    for id in candidates.into_iter().filter(|id| Some(*id) != except) {
        // The index finds candidates; the number itself decides.
        if find(firm_id, id).await?.as_ref() != Some(document) {
            continue;
        }
        let contact = crate::models::contact::find_contact(firm_id, id).await?;
        if contact.anonymized_at.is_none() {
            known.push(KnownContact {
                id,
                name: contact.name,
                contact_type: contact.contact_type,
            });
        }
    }
    Ok(known)
}

/// A number from before ADR 0095 that could not move to its place: it has wrong check digits, or the contact already had
/// another one. Shown masked until somebody saves the right document on the form of the client. Without digits when it
/// cannot be read.
pub async fn number_to_review(firm_id: i64, contact_id: i64) -> laravel::Result<Option<String>> {
    let left = db::query!("SELECT tax_document_encrypted FROM contacts WHERE firm_id={firm_id} AND id={contact_id}")
        .scalar::<Option<String>>()
        .await?
        .flatten();
    Ok(left.as_deref().map(masked_old_number))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kind_follows_from_a_valid_number() {
        let company = ClientDocument::parse("12.abc.345/01de-35").unwrap();
        assert_eq!((company.kind(), company.number()), ("cnpj", "12ABC34501DE35"));
        assert_eq!(company.formatted(), "12.ABC.345/01DE-35");
        let person = ClientDocument::parse("52998224725").unwrap();
        assert_eq!((person.kind(), person.formatted().as_str()), ("cpf", "529.982.247-25"));
        assert_eq!(person.masked(), "••••4725");
        for wrong in ["11111111111", "11222333000100", "12ABC34501DE36", ""] {
            assert!(ClientDocument::parse(wrong).is_none(), "{wrong}");
        }
    }
}

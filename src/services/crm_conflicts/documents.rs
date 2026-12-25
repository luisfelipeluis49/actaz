//! The CPF and CNPJ numbers of contacts, as keyed digests that can be compared with the document of an opposing party.
//! A number is in `finance_contact_documents` (encrypted) or comes from Domicílio (`domicilio_clients`).

use std::collections::HashMap;

use laravel::crypt::{self, Encrypter};
use laravel::db::query;

use crate::support::blind_index::firm_index;

use super::DOCUMENT_LABEL;
use super::budget::{Budget, set_statement_deadline};

/// Digest of a document under each key of the application, with the digits behind it.
pub(super) type DocumentIndexes = HashMap<String, String>;

/// The documents of the contacts that were read so far. A client with many cases is read once.
#[derive(Default)]
pub(super) struct Documents {
    by_contact: HashMap<i64, DocumentIndexes>,
    /// A number that no key opens was left out.
    pub(super) is_unreadable: bool,
}

impl Documents {
    pub(super) fn of(&self, contact_id: Option<i64>) -> Option<&DocumentIndexes> {
        self.by_contact.get(&contact_id?)
    }

    /// Reads the documents of the contacts that are not known yet; `false` when a limit is exceeded.
    pub(super) async fn load(
        &mut self,
        encrypter: &Encrypter,
        firm_id: i64,
        contact_ids: impl Iterator<Item = i64>,
        budget: &mut Budget,
    ) -> laravel::Result<bool> {
        let mut missing: Vec<_> = contact_ids.filter(|id| !self.by_contact.contains_key(id)).collect();
        missing.sort_unstable();
        missing.dedup();
        let Some(documents) = contact_documents(firm_id, &missing, budget).await? else {
            return Ok(false);
        };
        self.by_contact
            .extend(missing.into_iter().map(|id| (id, DocumentIndexes::new())));
        for (id, digits) in documents {
            self.is_unreadable |= digits.iter().any(Option::is_none);
            let indexes = document_indexes(encrypter, firm_id, digits.into_iter().flatten());
            self.by_contact.insert(id, indexes);
        }
        Ok(true)
    }
}

/// `None` when a limit is exceeded. A number that cannot be read is `None` in the list.
async fn contact_documents(
    firm_id: i64,
    contact_ids: &[i64],
    budget: &mut Budget,
) -> laravel::Result<Option<HashMap<i64, Vec<Option<String>>>>> {
    let mut documents = HashMap::<i64, Vec<Option<String>>>::new();
    if contact_ids.is_empty() {
        return Ok(Some(documents));
    }
    set_statement_deadline(budget.deadline).await?;
    let limit = budget.documents as i64 + 1;
    let rows = query!(
        "SELECT contact_id, cnpj, false FROM domicilio_clients
         WHERE firm_id = {firm_id} AND contact_id IN ({...contact_ids})
         UNION ALL
         SELECT contact_id, document_encrypted, true FROM finance_contact_documents
         WHERE firm_id = {firm_id} AND contact_id IN ({...contact_ids})
         LIMIT {limit}"
    )
    .select_as::<(i64, String, bool)>()
    .await?;
    if rows.len() > budget.documents {
        return Ok(None);
    }
    budget.documents -= rows.len();
    for (id, value, is_encrypted) in rows {
        let digits = if is_encrypted {
            readable(firm_id, id, &value)
        } else {
            Some(value)
        };
        documents.entry(id).or_default().push(digits);
    }
    Ok(Some(documents))
}

/// The number the firm has for the contact, for the record that stays after an erasure. The one of the client comes
/// before a CNPJ of Domicílio.
pub async fn contact_document(firm_id: i64, contact_id: i64) -> laravel::Result<Option<String>> {
    let encrypted = query!(
        "SELECT document_encrypted FROM finance_contact_documents
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .scalar::<String>()
    .await?;
    if let Some(digits) = encrypted.and_then(|value| readable(firm_id, contact_id, &value)) {
        return Ok(Some(digits));
    }
    let of_domicilio =
        query!("SELECT min(cnpj) FROM domicilio_clients WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
            .scalar::<Option<String>>()
            .await?;
    Ok(of_domicilio.flatten())
}

/// A number that no key opens must not stop the check of everybody else, nor an erasure: the name still counts.
fn readable(firm_id: i64, contact_id: i64, encrypted: &str) -> Option<String> {
    let digits = crypt::decrypt_string(encrypted).ok();
    if digits.is_none() {
        tracing::warn!(firm_id, contact_id, "document of a contact cannot be decrypted");
    }
    digits
}

fn document_indexes(encrypter: &Encrypter, firm_id: i64, documents: impl Iterator<Item = String>) -> DocumentIndexes {
    let mut indexes = HashMap::new();
    for digits in documents {
        for key in encrypter.keys() {
            indexes.insert(firm_index(key, DOCUMENT_LABEL, firm_id, &digits), digits.clone());
        }
    }
    indexes
}

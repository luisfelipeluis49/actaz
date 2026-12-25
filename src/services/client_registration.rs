//! A person or company typed by the firm: "Novo cliente" and "Editar" (#519, ADR 0096).

use laravel::db::{self, Transaction};
use laravel::model::create;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::events::ContactCreated;
use crate::models::contact::find_contact;
use crate::models::{Contact, record_activity};
use crate::services::client_documents::{self, ClientDocument, Writer};
use crate::services::nfse::{ClientAddress, client_address, save_address_tx};
use crate::services::{contact_match_keys, portal};

/// The form as the person filled it in.
pub struct TypedClient {
    pub is_company: bool,
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    /// Whom to talk to at a company.
    pub contact_person: Option<String>,
    pub document: Option<String>,
    pub address: ClientAddress,
}

/// The same form with its document and address checked.
pub struct CheckedClient {
    is_company: bool,
    name: String,
    email: Option<String>,
    phone: Option<String>,
    contact_person: Option<String>,
    pub document: Option<ClientDocument>,
    address: Option<ClientAddress>,
}

fn filled(value: Option<String>) -> Option<String> {
    value.map(|text| text.trim().to_owned()).filter(|text| !text.is_empty())
}

impl TypedClient {
    /// Adds every problem to `errors`, so the person sees all of them at once. `stored` is the document the contact has.
    pub fn check(self, stored: Option<&ClientDocument>, errors: &mut InvalidInput) -> CheckedClient {
        let address = self.address.checked().unwrap_or_else(|problems| {
            for (field, message) in problems {
                errors.add(field, message);
            }
            None
        });
        let typed = filled(self.document);
        if address.is_some() && typed.is_none() && stored.is_none() {
            errors.add(
                "document",
                "O endereço fica guardado junto do CPF ou CNPJ. Informe também o documento.",
            );
        }
        let document = check_document(self.is_company, typed, stored, errors);
        CheckedClient {
            is_company: self.is_company,
            name: self.name.trim().to_owned(),
            email: filled(self.email),
            phone: filled(self.phone),
            contact_person: filled(self.contact_person).filter(|_| self.is_company),
            document,
            address,
        }
    }
}

fn check_document(
    is_company: bool,
    typed: Option<String>,
    stored: Option<&ClientDocument>,
    errors: &mut InvalidInput,
) -> Option<ClientDocument> {
    let Some(typed) = typed else {
        if stored.is_some() {
            errors.add(
                "document",
                "Este contato já tem um CPF ou CNPJ. Ele pode ser trocado, mas não pode ficar em branco.",
            );
        }
        return None;
    };
    let document = ClientDocument::parse(&typed).filter(|document| document.is_company() == is_company);
    if document.is_none() {
        errors.add("document", client_documents::invalid_document_message(is_company));
    }
    document
}

/// Registers a client without a lead before it. The basis for the data is the contract, as for a won lead (ADR 0096).
pub async fn create_client(firm_id: i64, client: &CheckedClient, writer: Writer) -> laravel::Result<i64> {
    db::transaction(async |tx| {
        let contact = create!(Contact {
            firm_id: firm_id,
            contact_type: "client",
            is_company: client.is_company,
            status: "active",
            source: "manual",
            name: client.name.clone(),
            email: client.email.clone(),
            phone: client.phone.clone(),
            contact_person: client.contact_person.clone(),
            legal_basis: Some("lgpd_7_v".to_owned()),
        })
        .await?;
        let ids = (firm_id, contact.id);
        if let Some(document) = &client.document {
            client_documents::save_tx(tx, ids, document, writer).await?;
            save_address_tx(tx, ids, client.address.as_ref()).await?;
        }
        contact_match_keys::recompute_for_contact(tx, firm_id, contact.id).await?;
        ContactCreated {
            firm_id,
            actor_user_id: writer.user_id,
            contact_id: contact.id,
            source: contact.source.clone(),
        }
        .dispatch()
        .await?;
        Ok(contact.id)
    })
    .await
}

const STALE: &str = "Os dados deste contato mudaram depois que você abriu esta página. Recarregue a página, confira os dados e salve de novo.";

/// The version of a contact and of its document. The form sends back the one it was opened with.
pub async fn revision(firm_id: i64, contact_id: i64) -> laravel::Result<String> {
    let contact = db::query!(
        "SELECT COALESCE(updated_at::text, '') FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id}"
    )
    .scalar::<String>()
    .await?;
    let document = db::query!(
        "SELECT updated_at::text FROM finance_contact_documents WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .scalar::<String>()
    .await?;
    Ok(format!(
        "{}|{}",
        contact.unwrap_or_default(),
        document.unwrap_or_default()
    ))
}

/// Refuses a form that was opened before somebody else saved the same contact: it would bring the old values back.
pub async fn ensure_current(firm_id: i64, contact_id: i64, shown: Option<&str>) -> laravel::Result<()> {
    if shown == Some(revision(firm_id, contact_id).await?.as_str()) {
        return Ok(());
    }
    Err(InvalidInput::new().with("revision", STALE).into())
}

/// The contact first and its document second, as `client_documents::save_tx` does. `NO KEY`, so that the edit does not
/// wait for a portal login that stores a row of this contact, while the login waits for the portal access.
async fn lock_tx(tx: &mut Transaction<'_>, (firm_id, contact_id): (i64, i64)) -> laravel::Result<()> {
    for sql in [
        "SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 FOR NO KEY UPDATE",
        "SELECT contact_id FROM finance_contact_documents WHERE firm_id = $1 AND contact_id = $2 FOR UPDATE",
    ] {
        tx.query(sql).bind(firm_id).bind(contact_id).scalar::<i64>().await?;
    }
    Ok(())
}

/// What the form changes, against the values under the lock.
struct Changes {
    fields: Vec<&'static str>,
    email: bool,
    document: bool,
    address: bool,
    /// An old number waited for a person to look at it, and this form shows it.
    settles_old_number: bool,
}

async fn changes(ids: (i64, i64), client: &CheckedClient) -> laravel::Result<Changes> {
    let before = find_contact(ids.0, ids.1).await?;
    let has_document = client.document.is_some();
    let document = has_document && client.document != client_documents::find(ids.0, ids.1).await?;
    let address = has_document && client.address != client_address(ids.0, ids.1).await?;
    let old_number = client_documents::number_to_review(ids.0, ids.1).await?;
    let settles_old_number = has_document && old_number.is_some();
    Ok(Changes {
        fields: changed_fields(&before, client, document || settles_old_number, address),
        email: before.email != client.email,
        document,
        address,
        settles_old_number,
    })
}

/// Changes a client or a lead. `shown` is the revision the form was opened with. A form sent without a change writes and
/// logs nothing.
pub async fn update_client(
    ids: (i64, i64),
    shown: Option<&str>,
    client: &CheckedClient,
    writer: Writer,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_tx(tx, ids).await?;
        ensure_current(ids.0, ids.1, shown).await?;
        let changes = changes(ids, client).await?;
        if changes.fields.is_empty() {
            return Ok(());
        }
        write_changes_tx(tx, ids, client, &changes, writer).await?;
        // Which fields changed, never what they hold.
        record_activity(
            Some(ids.0),
            writer.user_id,
            "contact.updated",
            Some("Contact"),
            Some(ids.1),
            json!({ "fields": changes.fields }),
        )
        .await?;
        Ok(())
    })
    .await
}

async fn write_changes_tx(
    tx: &mut Transaction<'_>,
    ids: (i64, i64),
    client: &CheckedClient,
    changes: &Changes,
    writer: Writer,
) -> laravel::Result<()> {
    update_contact_tx(tx, ids, client).await?;
    if changes.settles_old_number {
        client_documents::forget_old_number_tx(tx, ids).await?;
    }
    if let Some(document) = client.document.as_ref().filter(|_| changes.document) {
        client_documents::save_tx(tx, ids, document, writer).await?;
    }
    // Another number drops the stored address, so the one of the form is written again.
    if changes.address || changes.document {
        save_address_tx(tx, ids, client.address.as_ref()).await?;
    }
    if changes.email {
        portal::end_access_of_old_email_tx(tx, ids.0, ids.1).await?;
    }
    contact_match_keys::recompute_for_contact(tx, ids.0, ids.1).await
}

fn changed_fields(before: &Contact, client: &CheckedClient, document: bool, address: bool) -> Vec<&'static str> {
    [
        ("kind", before.is_company != client.is_company),
        ("name", before.name != client.name),
        ("email", before.email != client.email),
        ("phone", before.phone != client.phone),
        ("contact_person", before.contact_person != client.contact_person),
        ("document", document),
        ("address", address),
    ]
    .into_iter()
    .filter_map(|(field, changed)| changed.then_some(field))
    .collect()
}

async fn update_contact_tx(
    tx: &mut Transaction<'_>,
    (firm_id, contact_id): (i64, i64),
    client: &CheckedClient,
) -> laravel::Result<()> {
    // Only a company can be in the Simples Nacional.
    let updated = tx
        .query(
            "UPDATE contacts SET is_company = $3, name = $4, email = $5, phone = $6, contact_person = $7,
                is_simples_nacional = CASE WHEN $3 THEN is_simples_nacional END, updated_at = now()
             WHERE firm_id = $1 AND id = $2 AND anonymized_at IS NULL",
        )
        .bind(firm_id)
        .bind(contact_id)
        .bind(client.is_company)
        .bind(client.name.as_str())
        .bind(client.email.as_deref())
        .bind(client.phone.as_deref())
        .bind(client.contact_person.as_deref())
        .update()
        .await?;
    if updated == 0 {
        return Err(laravel::abort(404));
    }
    Ok(())
}

impl CheckedClient {
    /// The portal sends its login to this address.
    pub fn new_email(&self, contact: &Contact) -> Option<Option<&str>> {
        (self.email != contact.email).then_some(self.email.as_deref())
    }
}

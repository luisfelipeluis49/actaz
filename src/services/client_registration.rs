//! A person or company typed by the firm: "Novo cliente" and "Editar" (#519, ADR 0095).

use laravel::db::{self, Transaction};
use laravel::model::create;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::events::ContactCreated;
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

/// Registers a client without a lead before it. The basis for the data is the contract, as for a won lead (ADR 0095).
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

/// Changes a client or a lead. A form sent without a change writes and logs nothing.
pub async fn update_client(before: &Contact, client: &CheckedClient, writer: Writer) -> laravel::Result<()> {
    let ids = (before.firm_id, before.id);
    let old_document = client_documents::find(ids.0, ids.1).await?;
    let old_address = client_address(ids.0, ids.1).await?;
    // Saving the form also settles an old number that waited for a person to look at it.
    let to_review = client_documents::number_to_review(ids.0, ids.1).await?;
    let document_changed = client.document != old_document || (client.document.is_some() && to_review.is_some());
    let changed = changed_fields(before, client, document_changed, old_address != client.address);
    if changed.is_empty() {
        return Ok(());
    }
    db::transaction(async |tx| {
        update_contact_tx(tx, ids, client).await?;
        if let Some(document) = client.document.as_ref().filter(|_| document_changed) {
            client_documents::save_tx(tx, ids, document, writer).await?;
        }
        if client.document.is_some() && (document_changed || old_address != client.address) {
            save_address_tx(tx, ids, client.address.as_ref()).await?;
        }
        if before.email != client.email {
            portal::end_open_logins_tx(tx, ids.0, ids.1).await?;
        }
        contact_match_keys::recompute_for_contact(tx, ids.0, ids.1).await
    })
    .await?;
    // Which fields changed, never what they hold.
    record_activity(
        Some(ids.0),
        writer.user_id,
        "contact.updated",
        Some("Contact"),
        Some(ids.1),
        json!({ "fields": changed }),
    )
    .await?;
    Ok(())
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
    pub fn changes_email(&self, contact: &Contact) -> bool {
        self.email != contact.email
    }
}

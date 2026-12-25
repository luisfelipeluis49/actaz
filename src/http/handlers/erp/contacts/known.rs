//! A member types a lead whose e-mail or phone the firm already has (#519). Nothing is saved before the member says
//! whether it is the same person.

use laravel::db;
use laravel::inertia;
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::models::{Contact, ContactPolicy, User};
use crate::services::channel_capture::{CaptureSender, matching};

/// The field of the refusal. The page keeps what was typed and shows the question.
const FIELD: &str = "known_contact";
const ASK: &str = "Já existe contato com este e-mail ou telefone. Escolha o que fazer.";
const CHANGED: &str = "O contato escolhido não tem este e-mail ou telefone. Confira os dados e salve novamente.";

/// What the member decided in the question.
pub(super) struct Decision {
    pub existing_contact_id: Option<i64>,
    pub another_person: bool,
}

#[derive(Serialize)]
struct KnownContact {
    id: i64,
    name: String,
    contact_type: String,
    matched_by: &'static str,
}

/// Lets the entry pass when nobody has the e-mail or the phone, or when the member decided. Otherwise asks.
pub(super) async fn ensure_decided(
    user: &User,
    firm_id: i64,
    sender: &CaptureSender,
    decision: &Decision,
) -> laravel::Result<()> {
    let known = db::transaction(async |tx| matching::known_contacts(tx, firm_id, sender).await).await?;
    let is_decided = match decision.existing_contact_id {
        Some(chosen) => known.iter().any(|(_, id)| *id == chosen),
        None => known.is_empty() || decision.another_person,
    };
    if is_decided {
        return Ok(());
    }
    // Who may add contacts but not read them learns only that one exists.
    if ContactPolicy::view_any(user, firm_id).await {
        let mut shown = Vec::new();
        for (matched_by, id) in &known {
            let contact = Contact::query()
                .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(*id))
                .first_or_fail()
                .await?;
            shown.push(KnownContact {
                id: contact.id,
                name: contact.name,
                contact_type: contact.contact_type,
                matched_by: matched_by.key(),
            });
        }
        inertia::flash("known_contacts", shown)?;
    }
    let mut errors = InvalidInput::new();
    errors.add(FIELD, if known.is_empty() { CHANGED } else { ASK });
    Err(errors.into())
}

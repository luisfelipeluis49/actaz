//! A member types a lead whose e-mail or phone the firm already has (#519). Nothing is saved before the member says
//! whether it is the same person.

use laravel::inertia;
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::models::Contact;
use crate::services::channel_capture::MatchedBy;

/// The field of the refusal. The page keeps what was typed and shows the question.
const FIELD: &str = "known_contact";
const ASK: &str = "Já existe contato com este e-mail ou telefone. Escolha o que fazer.";
const CHANGED: &str = "O contato escolhido não tem este e-mail ou telefone. Confira os dados e salve novamente.";

#[derive(Serialize)]
struct KnownContact {
    id: i64,
    name: String,
    contact_type: String,
    matched_by: &'static str,
}

/// The refusal of an entry that waits for a decision. Who may add contacts but not read them learns only that one exists.
pub(super) async fn question(
    firm_id: i64,
    known: &[(MatchedBy, i64)],
    can_view: bool,
) -> laravel::Result<laravel::Error> {
    if can_view {
        inertia::flash("known_contacts", shown(firm_id, known).await?)?;
    }
    let mut errors = InvalidInput::new();
    errors.add(FIELD, if known.is_empty() { CHANGED } else { ASK });
    Ok(errors.into())
}

async fn shown(firm_id: i64, known: &[(MatchedBy, i64)]) -> laravel::Result<Vec<KnownContact>> {
    let mut shown = Vec::new();
    for (matched_by, id) in known {
        let contact = Contact::query()
            .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(*id))
            .first()
            .await?;
        shown.extend(contact.map(|contact| KnownContact {
            id: contact.id,
            name: contact.name,
            contact_type: contact.contact_type,
            matched_by: matched_by.key(),
        }));
    }
    Ok(shown)
}

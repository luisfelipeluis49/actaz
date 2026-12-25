//! The records a generated document is about, as the pickers of the page show them (#519).

use serde::Serialize;

use crate::models::{Contact, LegalCase};

/// A chosen case or contact: its id and what the person calls it.
#[derive(Debug, Clone, Serialize)]
pub struct Subject {
    pub id: i64,
    pub label: String,
}

impl From<LegalCase> for Subject {
    fn from(case: LegalCase) -> Self {
        Self {
            id: case.id,
            label: case.text().title,
        }
    }
}

impl From<Contact> for Subject {
    fn from(contact: Contact) -> Self {
        Self {
            id: contact.id,
            label: contact.name,
        }
    }
}

//! What is checked: an opportunity (#114) or a registered case (#519), with a contact and opposing parties, or a contact
//! alone.

use laravel::db::{self, query};
use serde_json::{Value, json};

use crate::models::LEVEL_NORMAL;
use crate::models::opportunity::{Opportunity, OpportunityPolicy};
use crate::models::{Contact, LegalCase, LegalCasePolicy, User, record_activity};

use super::party_names::party_names;
use super::party_words::names_somebody;

#[derive(Clone, Copy)]
pub enum Subject<'a> {
    Opportunity(&'a Opportunity),
    Case(&'a LegalCase),
    /// Somebody who has no opportunity, before the office takes them as a client. Only the person is compared: the
    /// opposing parties of their opportunities and cases are not. The result cannot be cleared, because a clearance
    /// belongs to an opportunity or a case.
    Contact(&'a Contact),
}

impl<'a> From<&'a Contact> for Subject<'a> {
    fn from(contact: &'a Contact) -> Self {
        Self::Contact(contact)
    }
}

impl<'a> From<&'a Opportunity> for Subject<'a> {
    fn from(opportunity: &'a Opportunity) -> Self {
        Self::Opportunity(opportunity)
    }
}

impl<'a> From<&'a LegalCase> for Subject<'a> {
    fn from(legal_case: &'a LegalCase) -> Self {
        Self::Case(legal_case)
    }
}

/// One opposing party of the subject. The text may name several people, or nobody: "não informado".
pub(super) struct Party {
    pub(super) id: i64,
    /// As the subject writes it.
    pub(super) text: String,
    pub(super) name_keys: Vec<String>,
    /// The CPF or CNPJ, encrypted.
    pub(super) document: Option<String>,
    pub(super) document_index: Option<String>,
}

impl Party {
    /// Nothing to compare: neither a name nor a document.
    pub(super) fn is_unknown(&self) -> bool {
        self.name_keys.is_empty() && self.document_index.is_none()
    }
}

/// The only opposing party of a case. `0` is the contact, and an opportunity uses the ids of its rows.
const CASE_PARTY: i64 = -1;

impl Subject<'_> {
    pub(super) fn firm_id(self) -> i64 {
        match self {
            Self::Opportunity(opportunity) => opportunity.firm_id,
            Self::Case(legal_case) => legal_case.firm_id,
            Self::Contact(contact) => contact.firm_id,
        }
    }

    pub(super) fn contact_id(self) -> Option<i64> {
        match self {
            Self::Opportunity(opportunity) => Some(opportunity.contact_id),
            Self::Case(legal_case) => legal_case.contact_id,
            Self::Contact(contact) => Some(contact.id),
        }
    }

    pub(super) fn opportunity_id(self) -> Option<i64> {
        match self {
            Self::Opportunity(opportunity) => Some(opportunity.id),
            Self::Case(_) | Self::Contact(_) => None,
        }
    }

    pub(super) fn case_id(self) -> Option<i64> {
        match self {
            Self::Opportunity(_) | Self::Contact(_) => None,
            Self::Case(legal_case) => Some(legal_case.id),
        }
    }

    /// The subject inside a fingerprint. Clearances of opportunities hold the plain id since #114: never change it. The
    /// contact of an opportunity never changes; the client of a case may, and a reason given for one says nothing about
    /// the next.
    pub(super) fn fingerprint_scope(self) -> Value {
        match self {
            Self::Opportunity(opportunity) => json!(opportunity.id),
            Self::Case(_) | Self::Contact(_) => json!(self.snapshot_scope()),
        }
    }

    pub(super) fn snapshot_scope(self) -> String {
        match self {
            Self::Opportunity(opportunity) => opportunity.id.to_string(),
            Self::Case(legal_case) => {
                let client = legal_case.contact_id.map_or("none".to_owned(), |id| id.to_string());
                format!("case:{}:client:{client}", legal_case.id)
            }
            Self::Contact(contact) => format!("contact:{}", contact.id),
        }
    }

    /// Whether the text of the opposing parties may be repeated to people who cannot see the record: not for a sealed or
    /// confidential case.
    pub(super) fn is_ordinary(self) -> bool {
        match self {
            Self::Opportunity(_) | Self::Contact(_) => true,
            Self::Case(legal_case) => !legal_case.is_sealed && legal_case.confidentiality_level == LEVEL_NORMAL,
        }
    }

    pub(super) async fn can_clear(self, actor: &User) -> bool {
        match self {
            Self::Opportunity(opportunity) => OpportunityPolicy::clear_conflicts(actor, opportunity).await,
            Self::Case(legal_case) => LegalCasePolicy::clear_conflicts(actor, legal_case).await,
            Self::Contact(_) => false,
        }
    }

    /// The opposing parties; `None` when there are more than `max`.
    pub(super) async fn parties(self, max: i64) -> laravel::Result<Option<Vec<Party>>> {
        match self {
            Self::Opportunity(opportunity) => opportunity_parties(opportunity, max).await,
            Self::Case(legal_case) => Ok(Some(case_party(legal_case).into_iter().collect())),
            Self::Contact(_) => Ok(Some(Vec::new())),
        }
    }

    /// Whether the case has a text for the opposing party that names nobody. The rows of an opportunity say it
    /// themselves ([`Party::is_unknown`]).
    pub(super) fn has_unnamed_party(self) -> bool {
        match self {
            Self::Opportunity(_) | Self::Contact(_) => false,
            Self::Case(legal_case) => legal_case.real_text().is_ok_and(|text| {
                text.opposing_party
                    .is_some_and(|text| !text.trim().is_empty() && !names_somebody(&text))
            }),
        }
    }

    /// Whether the case may have an opposing party that nobody can read (#519).
    pub(super) fn has_unreadable_party(self) -> bool {
        matches!(self, Self::Case(legal_case) if legal_case.has_unreadable_text())
    }

    /// Writes `opportunity.<event>`, `legal_case.<event>` or `contact.<event>`. Ids and counts only: never a name, a document or a reason.
    pub async fn log(self, actor: &User, event: &str, metadata: Value) -> laravel::Result<()> {
        let (prefix, subject_type, id) = match self {
            Self::Opportunity(opportunity) => ("opportunity", "Opportunity", opportunity.id),
            Self::Case(legal_case) => ("legal_case", "LegalCase", legal_case.id),
            Self::Contact(contact) => ("contact", "contact", contact.id),
        };
        let action = format!("{prefix}.{event}");
        record_activity(
            Some(self.firm_id()),
            Some(actor.id),
            &action,
            Some(subject_type),
            Some(id),
            metadata,
        )
        .await?;
        Ok(())
    }
}

#[derive(db::FromRow)]
struct PartyRow {
    id: i64,
    name: String,
    name_key: String,
    document: Option<String>,
    document_index: Option<String>,
}

async fn opportunity_parties(opportunity: &Opportunity, max: i64) -> laravel::Result<Option<Vec<Party>>> {
    let (firm_id, opportunity_id, limit) = (opportunity.firm_id, opportunity.id, max + 1);
    let rows = query!(
        "SELECT id, name, name_key, document, document_index FROM opportunity_opposing_parties
        WHERE firm_id = {firm_id} AND opportunity_id = {opportunity_id} ORDER BY id LIMIT {limit}"
    )
    .select_as::<PartyRow>()
    .await?;
    if rows.len() as i64 > max {
        return Ok(None);
    }
    let parties = rows.into_iter().map(|row| Party {
        id: row.id,
        name_keys: party_names(&row.name, Some(row.name_key)),
        text: row.name,
        document: row.document,
        document_index: row.document_index,
    });
    Ok(Some(parties.collect()))
}

fn case_party(legal_case: &LegalCase) -> Option<Party> {
    let text = legal_case.real_text().ok()?.opposing_party?;
    names_somebody(&text).then(|| Party {
        id: CASE_PARTY,
        name_keys: party_names(&text, None),
        text,
        document: None,
        document_index: None,
    })
}

//! What is checked: an opportunity (#114) or a registered case (#519). Both have a contact and opposing parties.

use laravel::db::{self, query};
use serde_json::{Value, json};

use crate::models::opportunity::{Opportunity, OpportunityPolicy};
use crate::models::{LegalCase, LegalCasePolicy, User, record_activity};

use super::matching::party_names;

#[derive(Clone, Copy)]
pub enum Subject<'a> {
    Opportunity(&'a Opportunity),
    Case(&'a LegalCase),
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

/// One opposing party of the subject. The text of a case may name several people, so a party has one or more names.
pub(super) struct Party {
    pub(super) id: i64,
    pub(super) name_keys: Vec<String>,
    pub(super) document_index: Option<String>,
}

/// The only opposing party of a case. `0` is the contact, and an opportunity uses the ids of its rows.
const CASE_PARTY: i64 = -1;

impl Subject<'_> {
    pub(super) fn firm_id(self) -> i64 {
        match self {
            Self::Opportunity(opportunity) => opportunity.firm_id,
            Self::Case(legal_case) => legal_case.firm_id,
        }
    }

    pub(super) fn contact_id(self) -> Option<i64> {
        match self {
            Self::Opportunity(opportunity) => Some(opportunity.contact_id),
            Self::Case(legal_case) => legal_case.contact_id,
        }
    }

    pub(super) fn opportunity_id(self) -> Option<i64> {
        match self {
            Self::Opportunity(opportunity) => Some(opportunity.id),
            Self::Case(_) => None,
        }
    }

    pub(super) fn case_id(self) -> Option<i64> {
        match self {
            Self::Opportunity(_) => None,
            Self::Case(legal_case) => Some(legal_case.id),
        }
    }

    /// The subject inside a fingerprint. Clearances of opportunities hold the plain id since #114: never change it.
    pub(super) fn fingerprint_scope(self) -> Value {
        match self {
            Self::Opportunity(opportunity) => json!(opportunity.id),
            Self::Case(legal_case) => json!(format!("case:{}", legal_case.id)),
        }
    }

    pub(super) fn snapshot_scope(self) -> String {
        match self {
            Self::Opportunity(opportunity) => opportunity.id.to_string(),
            Self::Case(legal_case) => format!("case:{}", legal_case.id),
        }
    }

    pub(super) async fn can_clear(self, actor: &User) -> bool {
        match self {
            Self::Opportunity(opportunity) => OpportunityPolicy::clear_conflicts(actor, opportunity).await,
            Self::Case(legal_case) => LegalCasePolicy::clear_conflicts(actor, legal_case).await,
        }
    }

    /// The opposing parties; `None` when there are more than `max`.
    pub(super) async fn parties(self, max: i64) -> laravel::Result<Option<Vec<Party>>> {
        match self {
            Self::Opportunity(opportunity) => opportunity_parties(opportunity, max).await,
            Self::Case(legal_case) => Ok(Some(case_party(legal_case).into_iter().collect())),
        }
    }

    /// Writes `opportunity.<event>` or `legal_case.<event>`. Ids and counts only: never a name, a document or a reason.
    pub async fn log(self, actor: &User, event: &str, metadata: Value) -> laravel::Result<()> {
        let (prefix, subject_type, id) = match self {
            Self::Opportunity(opportunity) => ("opportunity", "Opportunity", opportunity.id),
            Self::Case(legal_case) => ("legal_case", "LegalCase", legal_case.id),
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
    name_key: String,
    document_index: Option<String>,
}

async fn opportunity_parties(opportunity: &Opportunity, max: i64) -> laravel::Result<Option<Vec<Party>>> {
    let (firm_id, opportunity_id, limit) = (opportunity.firm_id, opportunity.id, max + 1);
    let rows = query!(
        "SELECT id, name_key, document_index FROM opportunity_opposing_parties
        WHERE firm_id = {firm_id} AND opportunity_id = {opportunity_id} ORDER BY id LIMIT {limit}"
    )
    .select_as::<PartyRow>()
    .await?;
    if rows.len() as i64 > max {
        return Ok(None);
    }
    let parties = rows.into_iter().map(|row| Party {
        id: row.id,
        name_keys: vec![row.name_key],
        document_index: row.document_index,
    });
    Ok(Some(parties.collect()))
}

fn case_party(legal_case: &LegalCase) -> Option<Party> {
    let name_keys = party_names(legal_case.text().opposing_party.as_deref()?);
    (!name_keys[0].is_empty()).then_some(Party {
        id: CASE_PARTY,
        name_keys,
        document_index: None,
    })
}

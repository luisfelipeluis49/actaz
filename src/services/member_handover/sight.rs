//! Which open work a person may see: the case of an item, and the document of an obligation.

use std::collections::HashSet;

use super::work::OpenWork;
use crate::models::{LegalCase, User};
use crate::services::document_obligations::document_visible_to;

/// What counts as access.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Access {
    /// What the person sees at this moment, a break-glass grant included.
    Now,
    /// What stays. A break-glass grant ends after some hours, so nobody gets work on the strength of it.
    Lasting,
}

/// The cases and documents, out of a list of open work, that one person may see.
pub(super) struct Sight {
    cases: HashSet<i64>,
    documents: HashSet<i64>,
}

impl Sight {
    pub(super) async fn of(user_id: i64, firm_id: i64, items: &[OpenWork], access: Access) -> laravel::Result<Self> {
        Ok(Self {
            cases: visible_cases(user_id, firm_id, items, access).await?,
            documents: visible_documents(user_id, firm_id, items).await?,
        })
    }

    pub(super) fn covers(&self, item: &OpenWork) -> bool {
        self.covers_case(item) && self.covers_document(item)
    }

    pub(super) fn covers_document(&self, item: &OpenWork) -> bool {
        item.document_id.is_none_or(|id| self.documents.contains(&id))
    }

    pub(super) fn covers_case(&self, item: &OpenWork) -> bool {
        item.legal_case_id.is_none_or(|id| self.cases.contains(&id))
    }
}

async fn visible_cases(
    user_id: i64,
    firm_id: i64,
    items: &[OpenWork],
    access: Access,
) -> laravel::Result<HashSet<i64>> {
    let cases: HashSet<i64> = items.iter().filter_map(|item| item.legal_case_id).collect();
    if cases.is_empty() {
        return Ok(cases);
    }
    let visible = match access {
        Access::Now => LegalCase::visible_to(user_id, firm_id),
        Access::Lasting => LegalCase::lastingly_visible_to(user_id, firm_id),
    };
    let cases: Vec<i64> = cases.into_iter().collect();
    let seen = LegalCase::query()
        .filter(LegalCase::id.is_in(cases) & visible)
        .get()
        .await?;
    Ok(seen.into_iter().map(|legal_case| legal_case.id).collect())
}

/// The rule of the page "Vencimentos". Break-glass needs no second look here: a grant exists only for a confidential
/// case, and `covers` asks for the case as well.
async fn visible_documents(user_id: i64, firm_id: i64, items: &[OpenWork]) -> laravel::Result<HashSet<i64>> {
    let documents: HashSet<i64> = items.iter().filter_map(|item| item.document_id).collect();
    if documents.is_empty() {
        return Ok(documents);
    }
    let user = User::find_or_fail(user_id).await?;
    let mut seen = HashSet::new();
    for id in documents {
        if document_visible_to(&user, firm_id, id).await? {
            seen.insert(id);
        }
    }
    Ok(seen)
}

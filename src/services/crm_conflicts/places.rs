//! Where a match was found, for the person who may see it: the case, or the contact behind another opportunity.

use std::collections::HashMap;

use laravel::db::query;

use crate::models::LegalCase;
use crate::models::legal_case::CaseText;

#[derive(Default)]
pub(super) struct Places {
    cases: HashMap<i64, CaseText>,
    leads: HashMap<i64, (i64, String)>,
}

impl Places {
    /// `case_ids` and `party_ids` are only the ones that the actor may see: the text of the others is never read.
    pub(super) async fn load(firm_id: i64, case_ids: Vec<i64>, party_ids: Vec<i64>) -> laravel::Result<Self> {
        Ok(Self {
            cases: case_texts(firm_id, case_ids).await?,
            leads: party_leads(firm_id, &party_ids).await?,
        })
    }

    pub(super) fn case(&self, id: i64) -> Option<&CaseText> {
        self.cases.get(&id)
    }

    /// The contact whose opportunity names this opposing party.
    pub(super) fn lead(&self, party_id: i64) -> Option<&(i64, String)> {
        self.leads.get(&party_id)
    }
}

async fn case_texts(firm_id: i64, ids: Vec<i64>) -> laravel::Result<HashMap<i64, CaseText>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let cases = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.is_in(ids))
        .get()
        .await?;
    Ok(cases.into_iter().map(|case| (case.id, case.text())).collect())
}

async fn party_leads(firm_id: i64, ids: &[i64]) -> laravel::Result<HashMap<i64, (i64, String)>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = query!(
        "SELECT p.id, c.id, c.name FROM opportunity_opposing_parties p
         JOIN opportunities o ON o.firm_id = p.firm_id AND o.id = p.opportunity_id
         JOIN contacts c ON c.firm_id = o.firm_id AND c.id = o.contact_id
         WHERE p.firm_id = {firm_id} AND p.id IN ({...ids})"
    )
    .select_as::<(i64, i64, String)>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|(party_id, contact_id, name)| (party_id, (contact_id, name)))
        .collect())
}

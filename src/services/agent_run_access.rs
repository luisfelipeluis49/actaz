//! Which assistant runs must hide their content from a user (#52, #393).
//!
//! The one redaction rule behind the session page, the panel and the audit trail: a run is restricted as soon as one
//! case it is linked to, touched or proposes something for is sealed, or out of the user's reach.

use std::collections::{HashMap, HashSet};

use laravel::db;

use crate::models::{LegalCase, LegalCasePolicy, User};
use crate::services::agent_runtime::CasePickerItem;

/// What a user may see of the cases behind a list of runs, loaded with one query per table.
pub struct RunCaseAccess {
    visible_cases: HashMap<i64, CasePickerItem>,
    restricted_runs: HashSet<i64>,
}

impl RunCaseAccess {
    /// `linked_cases` holds, per run, the cases of its session, of the run itself and of its proposals. The cases its
    /// tool calls touched are added here.
    pub async fn load(
        user: &User,
        firm_id: i64,
        mut linked_cases: HashMap<i64, HashSet<i64>>,
    ) -> laravel::Result<Self> {
        let run_ids: Vec<i64> = linked_cases.keys().copied().collect();
        for (run_id, case_id) in touched_cases(firm_id, &run_ids).await? {
            linked_cases.entry(run_id).or_default().insert(case_id);
        }
        let case_ids: HashSet<i64> = linked_cases.values().flatten().copied().collect();
        let visible_cases = visible_cases(user, firm_id, case_ids.into_iter().collect()).await?;
        let is_open = |case_id: &i64| visible_cases.get(case_id).is_some_and(|case| !case.is_sealed);
        let restricted_runs = linked_cases
            .iter()
            .filter(|(_, case_ids)| !case_ids.iter().all(is_open))
            .map(|(run_id, _)| *run_id)
            .collect();
        Ok(Self {
            visible_cases,
            restricted_runs,
        })
    }

    pub fn is_restricted(&self, run_id: i64) -> bool {
        self.restricted_runs.contains(&run_id)
    }

    /// The case as the user may see it. A sealed case and one out of reach look the same.
    pub fn case_item(&self, case_id: i64) -> CasePickerItem {
        self.visible_cases
            .get(&case_id)
            .cloned()
            .unwrap_or_else(|| CasePickerItem::restricted(case_id))
    }
}

async fn touched_cases(firm_id: i64, run_ids: &[i64]) -> laravel::Result<Vec<(i64, i64)>> {
    if run_ids.is_empty() {
        return Ok(Vec::new());
    }
    db::query!(
        "SELECT DISTINCT run_id, legal_case_id FROM agent_tool_call_cases
         WHERE firm_id = {firm_id} AND run_id IN ({...run_ids})"
    )
    .select_as::<(i64, i64)>()
    .await
}

/// The cases the user may open, by the two checks of `agent_runtime::resolve_case`: the policy and `visible_to`.
async fn visible_cases(user: &User, firm_id: i64, case_ids: Vec<i64>) -> laravel::Result<HashMap<i64, CasePickerItem>> {
    if case_ids.is_empty() || !LegalCasePolicy::view_any(user, firm_id).await {
        return Ok(HashMap::new());
    }
    let cases = LegalCase::query()
        .filter(LegalCase::id.is_in(case_ids) & LegalCase::visible_to(user.id, firm_id))
        .get()
        .await?;
    Ok(cases.iter().map(|case| (case.id, CasePickerItem::new(case))).collect())
}

/// Whether a single run is restricted for `user`.
pub async fn run_has_inaccessible_case(
    user: &User,
    firm_id: i64,
    session_case_id: Option<i64>,
    run_case_id: Option<i64>,
    run_id: i64,
    proposal_case_ids: &[i64],
) -> laravel::Result<bool> {
    let linked_cases = session_case_id
        .into_iter()
        .chain(run_case_id)
        .chain(proposal_case_ids.iter().copied())
        .collect();
    let access = RunCaseAccess::load(user, firm_id, HashMap::from([(run_id, linked_cases)])).await?;
    Ok(access.is_restricted(run_id))
}

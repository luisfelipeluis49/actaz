use super::*;

/// The firm's matching keys: CNJ numbers of its cases, then active members' (OAB number, state) pairs.
pub(super) struct Matcher {
    pub(super) firm_id: i64,
    /// CNJ digits of cases whose numbers are queried.
    pub(super) queried_cases: BTreeSet<String>,
    /// (number, state) to the member holding it.
    pub(super) oab_pairs: BTreeMap<(String, String), i64>,
}

pub(super) enum Match {
    Case(i64),
    Oab(i64),
}

impl Matcher {
    pub(super) async fn load(firm_id: i64) -> laravel::Result<Self> {
        let queried_cases = queried_case_numbers(firm_id)
            .await?
            .into_iter()
            .map(|number| number.chars().filter(char::is_ascii_digit).collect::<String>())
            .filter(|digits| digits.len() == 20)
            .collect();

        let oab_pairs = MemberOabRegistration::active_pairs(firm_id)
            .await?
            .into_iter()
            .map(|r| ((r.number, r.state), r.user_id))
            .collect();

        Ok(Self {
            firm_id,
            queried_cases,
            oab_pairs,
        })
    }

    pub(super) fn queries(&self, plan: &ImportPlan) -> Vec<SourceQuery> {
        let mut queries: Vec<SourceQuery> = self
            .oab_pairs
            .keys()
            .map(|(number, state)| SourceQuery::ByOab {
                number: number.clone(),
                state: state.clone(),
                from: plan.from,
                to: plan.to,
            })
            .collect();

        if let Some(case_from) = plan.case_from {
            queries.extend(self.queried_cases.iter().map(|digits| SourceQuery::ByCaseNumber {
                digits: digits.clone(),
                from: case_from,
                to: plan.to,
            }));
        }

        queries
    }

    /// CNJ number first, then OAB pairs (spike 0007, matching steps 1 and 2).
    pub(super) async fn find(&self, item: &RawPublication) -> laravel::Result<Option<Match>> {
        if let Some(case_id) = self.case_for(item).await? {
            return Ok(Some(Match::Case(case_id)));
        }

        Ok(self.suggested_user(item).map(Match::Oab))
    }

    pub(super) async fn case_for(&self, item: &RawPublication) -> laravel::Result<Option<i64>> {
        let Some(number) = &item.case_number else {
            return Ok(None);
        };
        Ok(find_case_by_cnj(self.firm_id, number).await?.map(|c| c.id))
    }

    pub(super) fn suggested_user(&self, item: &RawPublication) -> Option<i64> {
        item.lawyers.iter().find_map(|lawyer| {
            let key = (lawyer.number.clone()?, lawyer.state.clone()?);
            self.oab_pairs.get(&key).copied()
        })
    }
}

/// The firm's case with this (masked) CNJ number, sealed ones included. System-level, with no user: matching must
/// still link a sealed case's publications; who may *see* them is decided by the inbox's `visible_cases`.
/// Sealed cases store no plain number, so this matches through #28's blind index (`LegalCase::cnj_condition`).
pub(super) async fn find_case_by_cnj(firm_id: i64, case_number: &str) -> laravel::Result<Option<LegalCase>> {
    let Ok(number) = crate::support::cnj::CnjNumber::parse(case_number) else {
        return Ok(None);
    };
    LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::cnj_condition(firm_id, &number)?)
        .order_by(LegalCase::id.asc())
        .first()
        .await
}

/// Masked CNJ numbers of the firm's active and suspended cases, for the weekly catch-up queries.
/// Sealed cases' numbers are read through `LegalCase::text()` (#28): their plain column is NULL.
pub(super) async fn queried_case_numbers(firm_id: i64) -> laravel::Result<Vec<String>> {
    Ok(LegalCase::query()
        .filter(
            LegalCase::firm_id.eq(firm_id)
                & (LegalCase::case_number.is_not_null() | LegalCase::is_sealed.eq(true))
                & LegalCase::status.is_in(QUERIED_CASE_STATUSES.iter().copied()),
        )
        .order_by(LegalCase::id.asc())
        .get()
        .await?
        .into_iter()
        .filter_map(|c| c.text().case_number)
        .collect())
}

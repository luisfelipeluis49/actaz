use laravel::db::{self, Condition};

use crate::models::LegalCase;
use crate::support::cnj::CnjNumber;
use crate::support::search::{digits_of, like_literal, words};

/// Text search of the cases: every word typed is in the title, number, subject, opposing party or client's name,
/// without accents or case. A sealed case's text is ciphertext, so it matches only through its client's name and,
/// by the whole CNJ number, its blind index.
///
/// The caller filters by `visible_to` as well: this answers what matches, not who may see it.
pub fn search_condition(firm_id: i64, term: &str) -> laravel::Result<Condition> {
    let words = words(term);
    let mut condition = db::all(words.iter().map(|word| word_condition(firm_id, word)));
    if let Ok(number) = CnjNumber::parse(term) {
        condition |= LegalCase::cnj_condition(firm_id, &number)?;
    }
    Ok(condition)
}

/// A `UNION` of the two places to look, so that each one is served by its trigram index.
fn word_condition(firm_id: i64, word: &str) -> Condition {
    let text = like_literal(word);
    let number = digits_of(word).map_or_else(|| text.clone(), |digits| like_literal(&digits));
    db::raw!(
        "legal_cases.id IN (
            SELECT open.id FROM legal_cases AS open
            WHERE open.firm_id = {firm_id} AND NOT open.is_sealed
              AND (legal_case_search_key(open.title, open.case_number, open.subject, open.opposing_party)
                       LIKE '%' || funnel_stage_name_key({text}) || '%'
                   OR legal_case_search_key(open.title, open.case_number, open.subject, open.opposing_party)
                       LIKE '%' || funnel_stage_name_key({number}) || '%')
            UNION
            SELECT theirs.id FROM contacts AS client
            JOIN legal_cases AS theirs ON theirs.contact_id = client.id AND theirs.firm_id = client.firm_id
            WHERE client.firm_id = {firm_id}
              AND funnel_stage_name_key(client.name) LIKE '%' || funnel_stage_name_key({text}) || '%')"
    )
    .into()
}
